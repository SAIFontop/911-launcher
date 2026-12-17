//! Live watcher (SYSTEM.md 2.2 "المراقبة الحية").
//!
//! `notify` on `FiveM.app` and `%APPDATA%\CitizenFX` (FiveM caches/logs ignored), events grouped
//! for 500 ms of quiet (max 2 s), then one `GameFileChanged` per path.
//!
//! Who changed it (⚑, docs/findings/files.md §6): writes made by this app are known exactly
//! ([`SelfWrites`]). Otherwise, at the moment the raw event arrives, the Windows Restart Manager is
//! asked which processes hold the file open (`RmGetList`). A writer that already closed the file is
//! not visible → `by_process: None` ("unknown").

use crate::index::{FileState, Index};
use crate::roots::Roots;
use l911_core::events::{CoreEvent, FileChangeKind};
use l911_core::{now_ms, EventBus};
use notify::{EventKind, RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const DEBOUNCE: Duration = Duration::from_millis(500);
pub const MAX_LATENCY: Duration = Duration::from_secs(2);
const LOG_CAPACITY: usize = 500;
/// Name reported for changes this app made itself.
pub const SELF_NAME: &str = "911 Launcher";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct WatchEvent {
    pub seq: u64,
    pub path: PathBuf,
    pub kind: FileChangeKind,
    pub by_process: Option<String>,
    pub at: i64,
    /// File state after the change (when inside the tracked scope).
    pub state: Option<FileState>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct WatchPage {
    pub events: Vec<WatchEvent>,
    /// Pass this as `since` next time.
    pub next: u64,
    pub watching: bool,
}

/// Ring buffer of recent changes, read by `watch_events(since)`.
#[derive(Default)]
pub struct WatchLog {
    events: Mutex<VecDeque<WatchEvent>>,
    seq: AtomicU64,
    pub watching: std::sync::atomic::AtomicBool,
}

impl WatchLog {
    pub fn push(&self, mut e: WatchEvent) -> WatchEvent {
        e.seq = self.seq.fetch_add(1, Ordering::SeqCst) + 1;
        let mut q = self.events.lock().unwrap_or_else(|x| x.into_inner());
        if q.len() == LOG_CAPACITY {
            q.pop_front();
        }
        q.push_back(e.clone());
        e
    }

    pub fn since(&self, since: u64) -> WatchPage {
        let q = self.events.lock().unwrap_or_else(|x| x.into_inner());
        WatchPage {
            events: q.iter().filter(|e| e.seq > since).cloned().collect(),
            next: self.seq.load(Ordering::SeqCst),
            watching: self.watching.load(Ordering::SeqCst),
        }
    }
}

/// Paths this app is writing right now (editor saves, restores, visual edits).
#[derive(Default)]
pub struct SelfWrites(Mutex<HashMap<String, Instant>>);

impl SelfWrites {
    pub fn mark(&self, p: &Path) {
        let mut m = self.0.lock().unwrap_or_else(|e| e.into_inner());
        m.retain(|_, t| t.elapsed() < Duration::from_secs(10));
        m.insert(crate::index::key(p), Instant::now());
    }

    pub fn is_self(&self, p: &Path) -> bool {
        let m = self.0.lock().unwrap_or_else(|e| e.into_inner());
        m.get(&crate::index::key(p)).is_some_and(|t| t.elapsed() < Duration::from_secs(5))
    }
}

#[derive(Debug, Clone)]
struct Raw {
    path: PathBuf,
    kind: RawKind,
    holder: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RawKind {
    Create,
    Modify,
    Rename,
    Remove,
}

#[derive(Debug, Default)]
struct Pending {
    created: bool,
    removed: bool,
    renamed: bool,
    holder: Option<String>,
}

/// Coalesces the raw events of one path into one change (or none: created then deleted).
fn coalesce(p: &Pending, exists: bool) -> Option<FileChangeKind> {
    match (exists, p.created, p.removed) {
        (false, true, _) => None,
        (false, false, _) => Some(FileChangeKind::Removed),
        (true, true, _) => Some(FileChangeKind::Created),
        (true, false, _) if p.renamed => Some(FileChangeKind::Renamed),
        (true, false, _) => Some(FileChangeKind::Modified),
    }
}

pub struct Shared {
    pub roots: Roots,
    pub index: Arc<Index>,
    pub log: Arc<WatchLog>,
    pub self_writes: Arc<SelfWrites>,
    pub bus: EventBus,
}

/// Running watcher; dropping it stops watching.
pub struct FileWatcher {
    _watcher: notify::RecommendedWatcher,
    task: tokio::task::JoinHandle<()>,
    log: Arc<WatchLog>,
}

impl Drop for FileWatcher {
    fn drop(&mut self) {
        self.task.abort();
        self.log.watching.store(false, Ordering::SeqCst);
    }
}

impl FileWatcher {
    /// Starts watching the roots. Must be called inside a tokio runtime.
    pub fn start(shared: Shared) -> notify::Result<FileWatcher> {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Raw>();
        let roots = shared.roots.clone();
        let self_writes = shared.self_writes.clone();
        let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            let Ok(ev) = res else { return };
            let kind = match ev.kind {
                EventKind::Create(_) => RawKind::Create,
                EventKind::Remove(_) => RawKind::Remove,
                EventKind::Modify(notify::event::ModifyKind::Name(_)) => RawKind::Rename,
                EventKind::Modify(_) => RawKind::Modify,
                _ => return,
            };
            for path in ev.paths {
                if roots.watch_ignored(&path) {
                    continue;
                }
                // Ask Windows who holds it *now*, before the writer closes it.
                let holder = if kind == RawKind::Remove || self_writes.is_self(&path) { None } else { file_holder(&path) };
                let _ = tx.send(Raw { path, kind, holder });
            }
        })?;
        for r in shared.roots.watch_roots() {
            if r.is_dir() {
                watcher.watch(&r, RecursiveMode::Recursive)?;
            }
        }
        let log = shared.log.clone();
        log.watching.store(true, Ordering::SeqCst);
        let task = tokio::spawn(async move {
            loop {
                let Some(first) = rx.recv().await else { return };
                let started = Instant::now();
                let mut batch: HashMap<PathBuf, Pending> = HashMap::new();
                add(&mut batch, first);
                loop {
                    let left = MAX_LATENCY.saturating_sub(started.elapsed());
                    if left.is_zero() {
                        break;
                    }
                    match tokio::time::timeout(DEBOUNCE.min(left), rx.recv()).await {
                        Ok(Some(r)) => add(&mut batch, r),
                        Ok(None) => return,
                        Err(_) => break,
                    }
                }
                flush(&shared, batch).await;
            }
        });
        Ok(FileWatcher { _watcher: watcher, task, log })
    }
}

fn add(batch: &mut HashMap<PathBuf, Pending>, r: Raw) {
    let p = batch.entry(r.path).or_default();
    match r.kind {
        RawKind::Create => p.created = true,
        RawKind::Remove => p.removed = true,
        RawKind::Rename => p.renamed = true,
        RawKind::Modify => {}
    }
    if p.holder.is_none() {
        p.holder = r.holder;
    }
}

async fn flush(shared: &Shared, batch: HashMap<PathBuf, Pending>) {
    let mut paths: Vec<_> = batch.into_iter().collect();
    paths.sort_by(|a, b| a.0.cmp(&b.0));
    for (path, pending) in paths {
        let meta = std::fs::metadata(&path).ok();
        if meta.as_ref().is_some_and(|m| m.is_dir()) {
            continue;
        }
        let Some(kind) = coalesce(&pending, meta.is_some()) else { continue };
        let by_process = if shared.self_writes.is_self(&path) { Some(SELF_NAME.to_string()) } else { pending.holder.clone() };
        let index = shared.index.clone();
        let p2 = path.clone();
        let state = tokio::task::spawn_blocking(move || index.refresh_path(&p2)).await.ok().flatten();
        shared.log.push(WatchEvent { seq: 0, path: path.clone(), kind, by_process: by_process.clone(), at: now_ms(), state });
        shared.bus.publish(CoreEvent::GameFileChanged { path: path.display().to_string(), kind, by_process });
    }
}

/// Image names of the processes (other than this one) that have `path` open, via the Restart Manager.
#[cfg(windows)]
pub fn file_holder(path: &Path) -> Option<String> {
    let me = std::process::id();
    holders(path).into_iter().find(|(pid, _)| *pid != me).map(|(_, n)| n).or_else(|| {
        // Only this process holds it: it is us.
        (!holders(path).is_empty()).then(|| SELF_NAME.to_string())
    })
}

#[cfg(not(windows))]
pub fn file_holder(_path: &Path) -> Option<String> {
    None
}

/// `(pid, exe file name)` of every process that has `path` open.
#[cfg(windows)]
pub fn holders(path: &Path) -> Vec<(u32, String)> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_MORE_DATA, ERROR_SUCCESS};
    use windows_sys::Win32::System::RestartManager::{
        RmEndSession, RmGetList, RmRegisterResources, RmStartSession, CCH_RM_SESSION_KEY, RM_PROCESS_INFO,
    };
    use windows_sys::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION};

    let mut out = Vec::new();
    unsafe {
        let mut session: u32 = 0;
        let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
        if RmStartSession(&mut session, 0, key.as_mut_ptr()) != ERROR_SUCCESS {
            return out;
        }
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let files = [wide.as_ptr()];
        if RmRegisterResources(session, 1, files.as_ptr(), 0, std::ptr::null(), 0, std::ptr::null()) == ERROR_SUCCESS {
            let mut needed: u32 = 0;
            let mut count: u32 = 0;
            let mut reasons: u32 = 0;
            let mut infos: Vec<RM_PROCESS_INFO> = Vec::new();
            let mut rc = RmGetList(session, &mut needed, &mut count, std::ptr::null_mut(), &mut reasons);
            if rc == ERROR_MORE_DATA && needed > 0 {
                infos = vec![std::mem::zeroed(); needed as usize];
                count = needed;
                rc = RmGetList(session, &mut needed, &mut count, infos.as_mut_ptr(), &mut reasons);
            }
            if rc == ERROR_SUCCESS {
                for info in infos.iter().take(count as usize) {
                    let pid = info.Process.dwProcessId;
                    let mut name = String::new();
                    let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
                    if !h.is_null() {
                        let mut buf = [0u16; 1024];
                        let mut len = buf.len() as u32;
                        if QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) != 0 {
                            let full = String::from_utf16_lossy(&buf[..len as usize]);
                            name = full.rsplit('\\').next().unwrap_or(&full).to_string();
                        }
                        CloseHandle(h);
                    }
                    if name.is_empty() {
                        let n = info.strAppName.iter().position(|&c| c == 0).unwrap_or(info.strAppName.len());
                        name = String::from_utf16_lossy(&info.strAppName[..n]);
                    }
                    out.push((pid, name));
                }
            }
        }
        RmEndSession(session);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coalescing() {
        let p = |c, r, n| Pending { created: c, removed: r, renamed: n, holder: None };
        assert_eq!(coalesce(&p(true, true, false), false), None);
        assert_eq!(coalesce(&p(false, true, false), false), Some(FileChangeKind::Removed));
        assert_eq!(coalesce(&p(true, false, false), true), Some(FileChangeKind::Created));
        assert_eq!(coalesce(&p(false, true, false), true), Some(FileChangeKind::Modified));
        assert_eq!(coalesce(&p(false, false, true), true), Some(FileChangeKind::Renamed));
        assert_eq!(coalesce(&p(false, false, false), true), Some(FileChangeKind::Modified));
    }

    #[test]
    fn log_ring_and_since() {
        let log = WatchLog::default();
        for i in 0..(LOG_CAPACITY + 5) {
            log.push(WatchEvent { seq: 0, path: PathBuf::from(format!("C:\\{i}")), kind: FileChangeKind::Modified, by_process: None, at: 0, state: None });
        }
        let all = log.since(0);
        assert_eq!(all.events.len(), LOG_CAPACITY);
        assert_eq!(all.next, (LOG_CAPACITY + 5) as u64);
        assert_eq!(log.since(all.next - 2).events.len(), 2);
    }

    #[cfg(windows)]
    #[test]
    fn restart_manager_sees_open_handle() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("held.txt");
        std::fs::write(&p, b"x").unwrap();
        assert!(holders(&p).is_empty());
        let _f = std::fs::OpenOptions::new().read(true).write(true).open(&p).unwrap();
        let h = holders(&p);
        assert!(h.iter().any(|(pid, _)| *pid == std::process::id()), "{h:?}");
        assert!(h[0].1.to_lowercase().ends_with(".exe"), "{h:?}");
        assert_eq!(file_holder(&p).as_deref(), Some(SELF_NAME));
    }
}
