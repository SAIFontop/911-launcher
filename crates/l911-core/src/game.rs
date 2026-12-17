//! Game watcher (SYSTEM.md 1.3).
//!
//! Polls the process list every second. Verified names (docs/findings/core.md §3):
//! - launcher: `FiveM.exe`
//! - game: `FiveM_b<build>_GTAProcess.exe`, `FiveM_cl2_b<build>_GTAProcess.exe`, `FiveM_GTAProcess.exe`
//!
//! States: `Idle → Launching → Running → Exited`. Publishes `GameStarted` / `GameExited`.
//! [`GameWatcher::is_running`] is `true` while the launcher **or** the game runs: every write to
//! FiveM files must be refused while it is `true`.

use crate::events::{CoreEvent, EventBus};
use crate::fsutil::now_ms;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::watch;

pub const POLL_INTERVAL: Duration = Duration::from_secs(1);
/// `Launching` falls back to `Idle` if neither launcher nor game shows up within this time.
pub const LAUNCH_GRACE: Duration = Duration::from_secs(90);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum GameState {
    Idle,
    Launching,
    Running,
    Exited,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ExitInfo {
    pub pid: u32,
    pub exit_code: Option<i32>,
    pub duration_s: u64,
    pub at: i64,
}

/// Snapshot for the UI and for sections.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct GameStatus {
    pub state: GameState,
    /// Launcher or game running (writes to FiveM files are refused).
    pub running: bool,
    pub launcher_pid: Option<u32>,
    pub game_pid: Option<u32>,
    pub build: Option<u32>,
    /// Second client (`PathCL2`).
    pub cl2: bool,
    /// Game process start, Unix ms.
    pub started_at: Option<i64>,
    pub last_exit: Option<ExitInfo>,
}

/// One process as seen by a [`ProcessSource`].
#[derive(Debug, Clone, PartialEq)]
pub struct ProcInfo {
    pub pid: u32,
    pub name: String,
    /// Unix seconds.
    pub start_time: u64,
    pub exe: Option<PathBuf>,
}

/// Where the process list comes from. Tests inject a fake.
pub trait ProcessSource: Send {
    fn snapshot(&mut self) -> Vec<ProcInfo>;
    /// Start tracking `pid` so its exit code can be read later (Windows keeps a handle open).
    fn track(&mut self, _pid: u32) {}
    /// Exit code of a tracked process that has exited.
    fn exit_code(&mut self, _pid: u32) -> Option<i32> {
        None
    }
}

/// Parsed game process name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameProcessName {
    pub build: Option<u32>,
    pub cl2: bool,
}

/// `FiveM_[cl2_][b<build>_]GTAProcess[.exe]` (case-insensitive).
pub fn parse_game_process(name: &str) -> Option<GameProcessName> {
    let lower = name.to_ascii_lowercase();
    let stem = lower.strip_suffix(".exe").unwrap_or(&lower);
    let rest = stem.strip_prefix("fivem_")?;
    let rest = rest.strip_suffix("gtaprocess")?;
    let (cl2, rest) = match rest.strip_prefix("cl2_") {
        Some(r) => (true, r),
        None => (false, rest),
    };
    if rest.is_empty() {
        return Some(GameProcessName { build: None, cl2 });
    }
    let digits = rest.strip_prefix('b')?.strip_suffix('_')?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(GameProcessName { build: digits.parse().ok(), cl2 })
}

pub fn is_launcher_process(name: &str) -> bool {
    name.eq_ignore_ascii_case("FiveM.exe") || name.eq_ignore_ascii_case("FiveM")
}

struct Inner {
    status: GameStatus,
    launching_since: Option<std::time::Instant>,
    game_start_unix_s: u64,
}

/// Cheap to clone; all clones share the same state.
#[derive(Clone)]
pub struct GameWatcher {
    inner: Arc<Mutex<Inner>>,
    running: Arc<AtomicBool>,
    running_tx: Arc<watch::Sender<bool>>,
    bus: EventBus,
}

impl GameWatcher {
    pub fn new(bus: EventBus) -> Self {
        let (tx, _) = watch::channel(false);
        GameWatcher {
            inner: Arc::new(Mutex::new(Inner {
                status: GameStatus {
                    state: GameState::Idle,
                    running: false,
                    launcher_pid: None,
                    game_pid: None,
                    build: None,
                    cl2: false,
                    started_at: None,
                    last_exit: None,
                },
                launching_since: None,
                game_start_unix_s: 0,
            })),
            running: Arc::new(AtomicBool::new(false)),
            running_tx: Arc::new(tx),
            bus,
        }
    }

    /// Launcher or game running. Lock-free; call it right before any write to FiveM files.
    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    /// Errors with `core.game_running` when FiveM runs.
    pub fn ensure_not_running(&self) -> crate::Result<()> {
        if self.is_running() {
            Err(crate::CoreError::GameRunning)
        } else {
            Ok(())
        }
    }

    pub fn status(&self) -> GameStatus {
        self.inner.lock().expect("game state").status.clone()
    }

    /// Fires on every change of [`Self::is_running`].
    pub fn subscribe_running(&self) -> watch::Receiver<bool> {
        self.running_tx.subscribe()
    }

    /// Called by the launch code right after spawning FiveM.
    pub fn mark_launching(&self) {
        let mut g = self.inner.lock().expect("game state");
        if g.status.state != GameState::Running {
            g.status.state = GameState::Launching;
            g.launching_since = Some(std::time::Instant::now());
        }
    }

    /// One poll: updates state from a process snapshot and publishes events. Public for tests.
    pub fn observe(&self, procs: &[ProcInfo], source: &mut dyn ProcessSource) {
        let launcher = procs.iter().find(|p| is_launcher_process(&p.name));
        let game = procs.iter().find_map(|p| parse_game_process(&p.name).map(|n| (p, n)));
        let mut events = Vec::new();
        {
            let mut g = self.inner.lock().expect("game state");
            g.status.launcher_pid = launcher.map(|p| p.pid);
            match (game, g.status.game_pid) {
                (Some((p, n)), None) => {
                    source.track(p.pid);
                    g.status.state = GameState::Running;
                    g.status.game_pid = Some(p.pid);
                    g.status.build = n.build;
                    g.status.cl2 = n.cl2;
                    let start_ms = if p.start_time > 0 { p.start_time as i64 * 1000 } else { now_ms() };
                    g.status.started_at = Some(start_ms);
                    g.game_start_unix_s = if p.start_time > 0 { p.start_time } else { (now_ms() / 1000) as u64 };
                    g.launching_since = None;
                    events.push(CoreEvent::GameStarted { pid: p.pid, build: n.build, at: start_ms });
                }
                (Some((p, _)), Some(old)) if p.pid != old => {
                    // Game restarted between two polls: treat as exit + start.
                    events.push(self.exit_event(&mut g, old, source));
                    drop(g);
                    for e in events {
                        self.bus.publish(e);
                    }
                    return self.observe(procs, source);
                }
                (None, Some(old)) => {
                    events.push(self.exit_event(&mut g, old, source));
                }
                _ => {}
            }
            if g.status.state == GameState::Launching {
                let expired = g.launching_since.is_some_and(|t| t.elapsed() > LAUNCH_GRACE);
                if expired && launcher.is_none() {
                    g.status.state = GameState::Idle;
                    g.launching_since = None;
                }
            }
            let running = launcher.is_some() || g.status.game_pid.is_some();
            g.status.running = running;
            if self.running.swap(running, Ordering::SeqCst) != running {
                self.running_tx.send_replace(running);
            }
        }
        for e in events {
            self.bus.publish(e);
        }
    }

    fn exit_event(&self, g: &mut Inner, pid: u32, source: &mut dyn ProcessSource) -> CoreEvent {
        let now = now_ms();
        let duration_s = ((now / 1000) as u64).saturating_sub(g.game_start_unix_s);
        let exit_code = source.exit_code(pid);
        let info = ExitInfo { pid, exit_code, duration_s, at: now };
        g.status.state = GameState::Exited;
        g.status.game_pid = None;
        g.status.started_at = None;
        g.status.last_exit = Some(info);
        CoreEvent::GameExited { pid, exit_code, duration_s, at: now }
    }

    /// Polling loop. Runs until the task is dropped.
    pub async fn run(self, mut source: Box<dyn ProcessSource>, interval: Duration) {
        let mut tick = tokio::time::interval(interval);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tick.tick().await;
            let (procs, s) = tokio::task::spawn_blocking(move || {
                let p = source.snapshot();
                (p, source)
            })
            .await
            .expect("process snapshot task");
            source = s;
            self.observe(&procs, source.as_mut());
        }
    }
}

/// Real process list via `sysinfo`, plus exit codes through process handles on Windows.
pub struct SysinfoSource {
    sys: sysinfo::System,
    #[cfg(windows)]
    handles: std::collections::HashMap<u32, win::ProcHandle>,
}

impl Default for SysinfoSource {
    fn default() -> Self {
        Self::new()
    }
}

impl SysinfoSource {
    pub fn new() -> Self {
        SysinfoSource {
            sys: sysinfo::System::new(),
            #[cfg(windows)]
            handles: Default::default(),
        }
    }
}

impl ProcessSource for SysinfoSource {
    fn snapshot(&mut self) -> Vec<ProcInfo> {
        use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, UpdateKind};
        self.sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet),
        );
        self.sys
            .processes()
            .values()
            .filter_map(|p| {
                let name = p.name().to_string_lossy().into_owned();
                let relevant = name.len() >= 5 && name[..5].eq_ignore_ascii_case("fivem");
                relevant.then(|| ProcInfo {
                    pid: p.pid().as_u32(),
                    name,
                    start_time: p.start_time(),
                    exe: p.exe().map(PathBuf::from),
                })
            })
            .collect()
    }

    #[cfg(windows)]
    fn track(&mut self, pid: u32) {
        if let Some(h) = win::ProcHandle::open(pid) {
            self.handles.insert(pid, h);
        }
    }

    #[cfg(windows)]
    fn exit_code(&mut self, pid: u32) -> Option<i32> {
        self.handles.remove(&pid).and_then(|h| h.exit_code())
    }
}

#[cfg(windows)]
mod win {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    };

    pub struct ProcHandle(HANDLE);
    // SAFETY: process handles are usable from any thread.
    unsafe impl Send for ProcHandle {}

    impl ProcHandle {
        pub fn open(pid: u32) -> Option<Self> {
            // SAFETY: plain OpenProcess; null checked.
            let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, 0, pid) };
            (!h.is_null()).then_some(ProcHandle(h))
        }
        pub fn exit_code(&self) -> Option<i32> {
            let mut code = 0u32;
            // SAFETY: valid handle owned by self.
            let ok = unsafe { GetExitCodeProcess(self.0, &mut code) };
            (ok != 0 && code != STILL_ACTIVE as u32).then_some(code as i32)
        }
    }

    impl Drop for ProcHandle {
        fn drop(&mut self) {
            // SAFETY: handle owned by self.
            unsafe { CloseHandle(self.0) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake {
        code: Option<i32>,
    }
    impl ProcessSource for Fake {
        fn snapshot(&mut self) -> Vec<ProcInfo> {
            vec![]
        }
        fn exit_code(&mut self, _pid: u32) -> Option<i32> {
            self.code
        }
    }

    fn p(pid: u32, name: &str) -> ProcInfo {
        ProcInfo { pid, name: name.into(), start_time: 1_700_000_000, exe: None }
    }

    #[test]
    fn process_names_from_findings() {
        assert_eq!(parse_game_process("FiveM_b3258_GTAProcess.exe"), Some(GameProcessName { build: Some(3258), cl2: false }));
        assert_eq!(parse_game_process("FiveM_cl2_b3889_GTAProcess.exe"), Some(GameProcessName { build: Some(3889), cl2: true }));
        assert_eq!(parse_game_process("FiveM_GTAProcess.exe"), Some(GameProcessName { build: None, cl2: false }));
        assert_eq!(parse_game_process("fivem_b2699_gtaprocess"), Some(GameProcessName { build: Some(2699), cl2: false }));
        for bad in ["FiveM_ChromeBrowser", "FiveM_ROSLauncher", "FiveM.exe", "FiveM_bX_GTAProcess.exe", "GTA5.exe", "FiveM_b_GTAProcess.exe"] {
            assert_eq!(parse_game_process(bad), None, "{bad}");
        }
        assert!(is_launcher_process("FiveM.exe"));
        assert!(!is_launcher_process("FiveM_DumpServer"));
    }

    #[test]
    fn lifecycle_and_events() {
        let bus = EventBus::new();
        let mut rx = bus.subscribe();
        let w = GameWatcher::new(bus);
        let mut src = Fake { code: Some(0) };
        let mut running = w.subscribe_running();

        w.mark_launching();
        assert_eq!(w.status().state, GameState::Launching);
        assert!(!w.is_running());

        w.observe(&[p(10, "FiveM.exe")], &mut src);
        assert!(w.is_running(), "launcher alone counts as running");
        assert!(running.has_changed().unwrap());
        assert!(*running.borrow_and_update());

        w.observe(&[p(10, "FiveM.exe"), p(11, "FiveM_b3258_GTAProcess.exe")], &mut src);
        let s = w.status();
        assert_eq!(s.state, GameState::Running);
        assert_eq!((s.game_pid, s.build), (Some(11), Some(3258)));
        match rx.try_recv().unwrap() {
            CoreEvent::GameStarted { pid, build, at } => {
                assert_eq!((pid, build, at), (11, Some(3258), 1_700_000_000_000));
            }
            e => panic!("unexpected {e:?}"),
        }

        w.observe(&[p(10, "FiveM.exe")], &mut src);
        assert_eq!(w.status().state, GameState::Exited);
        assert!(w.is_running(), "launcher still open");
        match rx.try_recv().unwrap() {
            CoreEvent::GameExited { pid, exit_code, .. } => assert_eq!((pid, exit_code), (11, Some(0))),
            e => panic!("unexpected {e:?}"),
        }

        w.observe(&[], &mut src);
        assert!(!w.is_running());
        assert!(w.ensure_not_running().is_ok());
        assert!(rx.try_recv().is_err(), "no extra events");
    }

    /// Contract with stats (docs/requests/stats.md #2): after a launcher restart the new watcher
    /// re-announces a game that was already running with the **process start time** and the same
    /// pid, never "now". Stats resumes the open session on exactly that (`pid` + `at`).
    #[test]
    fn restart_reannounces_running_game_with_process_start_time() {
        let bus = EventBus::new();
        let mut rx = bus.subscribe();
        // A fresh watcher = a launcher that was just restarted; the game has been up for hours.
        let w = GameWatcher::new(bus);
        let mut src = Fake { code: None };
        let started_unix_s = (now_ms() / 1000) as u64 - 3 * 3600;
        let game = ProcInfo { pid: 4242, name: "FiveM_b3258_GTAProcess.exe".into(), start_time: started_unix_s, exe: None };

        w.observe(std::slice::from_ref(&game), &mut src);
        match rx.try_recv().unwrap() {
            CoreEvent::GameStarted { pid, build, at } => {
                assert_eq!((pid, build), (4242, Some(3258)));
                assert_eq!(at, started_unix_s as i64 * 1000, "at must be the process start, not the time of the restart");
            }
            e => panic!("unexpected {e:?}"),
        }
        assert_eq!(w.status().started_at, Some(started_unix_s as i64 * 1000));

        // Later polls of the same process announce nothing again.
        w.observe(std::slice::from_ref(&game), &mut src);
        assert!(rx.try_recv().is_err());

        // On exit, the duration counts from the process start as well.
        w.observe(&[], &mut src);
        match rx.try_recv().unwrap() {
            CoreEvent::GameExited { pid, duration_s, .. } => {
                assert_eq!(pid, 4242);
                assert!(duration_s >= 3 * 3600, "{duration_s}");
            }
            e => panic!("unexpected {e:?}"),
        }
    }
}
