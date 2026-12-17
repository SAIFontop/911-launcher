//! Preflight pipeline through the real `Core`, on a temp FiveM install with a fake launcher.

use l911_core::events::StepStatus;
use l911_core::game::{ProcInfo, ProcessSource};
use l911_core::helper::HelperLaunch;
use l911_core::launch::Launcher;
use l911_core::paths::{AppDirs, PathRoots};
use l911_core::preflight::order;
use l911_core::settings::AppSettings;
use l911_core::{async_trait, Core, CoreConfig, CoreEvent, ErrorPayload, PreflightCtx, PreflightStep, StepOutcome};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default)]
struct FakeLauncher {
    calls: Mutex<Vec<(PathBuf, Vec<String>)>>,
}
impl Launcher for FakeLauncher {
    fn spawn(&self, exe: &Path, args: &[String]) -> l911_core::Result<u32> {
        self.calls.lock().unwrap().push((exe.to_path_buf(), args.to_vec()));
        Ok(4242)
    }
}

struct NoProcs;
impl ProcessSource for NoProcs {
    fn snapshot(&mut self) -> Vec<ProcInfo> {
        vec![]
    }
}

fn proc(pid: u32, name: &str) -> ProcInfo {
    ProcInfo { pid, name: name.into(), start_time: 0, exe: None }
}

struct Env {
    _dir: tempfile::TempDir,
    core: Arc<Core>,
    launcher: Arc<FakeLauncher>,
    mod_file: PathBuf,
}

fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let local = dir.path().join("Local");
    let app = local.join("FiveM/FiveM.app");
    fs::create_dir_all(app.join("mods")).unwrap();
    fs::create_dir_all(dir.path().join("Roaming/CitizenFX")).unwrap();
    fs::write(local.join("FiveM/FiveM.exe"), b"exe").unwrap();
    fs::write(app.join("CitizenFX_SubProcess_game_3258_aslr.bin"), b"b").unwrap();
    fs::write(app.join("CitizenFX.ini"), b"[Game]\nDefaultBuild=3258\n").unwrap();
    let mod_file = app.join("mods/blocked.rpf");
    fs::write(&mod_file, b"mod-content").unwrap();

    let launcher = Arc::new(FakeLauncher::default());
    let cfg = CoreConfig {
        dirs: AppDirs::new(dir.path().join("911Launcher")),
        path_roots: Some(PathRoots { local_appdata: local, appdata: dir.path().join("Roaming") }),
        launcher: launcher.clone(),
        process_source: Arc::new(|| Box::new(NoProcs)),
        helper_exe: PathBuf::from("none"),
        helper_launch: HelperLaunch::Unelevated,
    };
    let core = Core::new(cfg).unwrap();
    core.settings.update::<AppSettings>(|s| s.follow_timeout_s = 1).unwrap();
    Env { _dir: dir, core, launcher, mod_file }
}

/// Like the mods step: temporarily moves a mod aside (with backup + journal first).
struct DisableModStep(PathBuf);
#[async_trait]
impl PreflightStep for DisableModStep {
    fn id(&self) -> &str {
        "mods.compat"
    }
    fn order(&self) -> u16 {
        order::MODS_COMPAT
    }
    fn modifies_game_files(&self) -> bool {
        true
    }
    async fn run(&self, ctx: &PreflightCtx) -> Result<StepOutcome, ErrorPayload> {
        ctx.temp_change_files(self.id(), vec![self.0.clone()], "disable blocked.rpf").await?;
        fs::remove_file(&self.0).unwrap();
        Ok(StepOutcome::Ok(Some("1 mod disabled".into())))
    }
}

struct Failing {
    id: &'static str,
    order: u16,
    critical: bool,
}
#[async_trait]
impl PreflightStep for Failing {
    fn id(&self) -> &str {
        self.id
    }
    fn order(&self) -> u16 {
        self.order
    }
    fn critical(&self) -> bool {
        self.critical
    }
    async fn run(&self, ctx: &PreflightCtx) -> Result<StepOutcome, ErrorPayload> {
        // Journal a change of its own before failing: it must be undone too.
        ctx.journal(self.id, "test.noop", "x", serde_json::json!({}))?;
        Err(ErrorPayload::new("test.boom", Some("boom".into())))
    }
}

struct NoopUndo;
#[async_trait]
impl l911_core::journal::UndoHandler for NoopUndo {
    async fn undo(&self, _e: &l911_core::journal::JournalEntry) -> Result<(), ErrorPayload> {
        Ok(())
    }
}

fn statuses(r: &l911_core::preflight::PreflightReport) -> Vec<(String, StepStatus)> {
    r.steps.iter().map(|s| (s.step.clone(), s.status)).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn join_happy_path_then_revert_after_game_exit() {
    let e = env();
    let mut rx = e.core.events.subscribe();
    e.core.preflight.register(Arc::new(DisableModStep(e.mod_file.clone())));

    let r = e.core.join("127.0.0.1:30120", false).await.unwrap();
    assert!(r.ok, "{r:?}");
    assert_eq!(
        statuses(&r),
        vec![
            ("core.game_check".into(), StepStatus::Ok),
            ("core.build".into(), StepStatus::Skipped),
            ("mods.compat".into(), StepStatus::Ok),
            ("core.launch".into(), StepStatus::Ok),
            ("core.follow".into(), StepStatus::Warning),
        ]
    );
    assert_eq!(r.launched_pid, Some(4242));
    let calls = e.launcher.calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.ends_with("FiveM/FiveM.exe"));
    assert_eq!(calls[0].1, vec!["fivem://connect/127.0.0.1:30120".to_string()]);

    // Events: JoinRequested, then running/result pairs for each step.
    assert!(matches!(rx.recv().await.unwrap(), CoreEvent::JoinRequested { target } if target == "127.0.0.1:30120"));
    let mut seen = 0;
    while let Ok(ev) = rx.try_recv() {
        if let CoreEvent::PreflightStep(s) = ev {
            assert_eq!(s.session_id, r.session_id);
            seen += 1;
        }
    }
    assert!(seen >= 10, "running + result per step, got {seen}");

    // Temporary change is active while the game runs…
    assert!(!e.mod_file.exists());
    assert!(e.core.journal.has_pending(&r.session_id));
    let mut src = NoProcs;
    e.core.game.observe(&[proc(1, "FiveM.exe"), proc(2, "FiveM_b3258_GTAProcess.exe")], &mut src);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!e.mod_file.exists(), "not reverted while running");

    // …and undone automatically after GameExited + launcher closed.
    e.core.game.observe(&[], &mut src);
    for _ in 0..50 {
        if e.mod_file.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(fs::read(&e.mod_file).unwrap(), b"mod-content");
    assert!(!e.core.journal.has_pending(&r.session_id));
}

#[tokio::test(flavor = "multi_thread")]
async fn critical_failure_rolls_back_everything() {
    let e = env();
    e.core.journal.register_undo("test.noop", Arc::new(NoopUndo));
    e.core.preflight.register(Arc::new(DisableModStep(e.mod_file.clone())));
    e.core.preflight.register(Arc::new(Failing { id: "perf.session", order: order::PERF, critical: true }));

    let r = e.core.join("cfx.re/join/abc123", false).await.unwrap();
    assert!(!r.ok);
    assert_eq!(r.error.as_ref().unwrap().code, "test.boom");
    assert_eq!(
        statuses(&r),
        vec![
            ("core.game_check".into(), StepStatus::Ok),
            ("core.build".into(), StepStatus::Skipped),
            ("mods.compat".into(), StepStatus::Ok),
            ("perf.session".into(), StepStatus::Failed),
            ("mods.compat".into(), StepStatus::RolledBack),
            ("core.game_check".into(), StepStatus::RolledBack),
        ]
    );
    assert_eq!(fs::read(&e.mod_file).unwrap(), b"mod-content", "mod restored by rollback");
    assert!(e.core.journal.pending().is_empty());
    assert!(e.launcher.calls.lock().unwrap().is_empty(), "never launched");
}

#[tokio::test(flavor = "multi_thread")]
async fn non_critical_failure_is_skipped_and_its_changes_undone() {
    let e = env();
    e.core.journal.register_undo("test.noop", Arc::new(NoopUndo));
    e.core.preflight.register(Arc::new(Failing { id: "repair.cache", order: order::CACHE, critical: false }));
    let r = e.core.launch(false).await.unwrap();
    assert!(r.ok);
    assert!(statuses(&r).contains(&("repair.cache".into(), StepStatus::Skipped)));
    assert!(e.core.journal.pending().is_empty());
    assert_eq!(e.launcher.calls.lock().unwrap()[0].1, Vec::<String>::new(), "plain launch has no args");
}

#[tokio::test(flavor = "multi_thread")]
async fn running_game_requires_confirmation_and_skips_file_steps() {
    let e = env();
    e.core.preflight.register(Arc::new(DisableModStep(e.mod_file.clone())));
    let mut src = NoProcs;
    e.core.game.observe(&[proc(1, "FiveM.exe")], &mut src);

    let r = e.core.join("[2001:db8::1]:30120", false).await.unwrap();
    assert!(!r.ok);
    assert_eq!(r.error.unwrap().code, "core.game_running");
    assert!(e.launcher.calls.lock().unwrap().is_empty());

    let r = e.core.join("[2001:db8::1]:30120", true).await.unwrap();
    assert!(r.ok, "{r:?}");
    let st = statuses(&r);
    assert!(st.contains(&("core.game_check".into(), StepStatus::Warning)));
    assert!(st.contains(&("mods.compat".into(), StepStatus::Skipped)));
    assert!(st.contains(&("core.follow".into(), StepStatus::Skipped)));
    assert!(e.mod_file.exists(), "no file touched while the game runs");
    assert_eq!(e.launcher.calls.lock().unwrap()[0].1, vec!["fivem://connect/[2001:db8::1]:30120".to_string()]);
}

#[tokio::test(flavor = "multi_thread")]
async fn invalid_target_is_rejected_before_anything_runs() {
    let e = env();
    let mut rx = e.core.events.subscribe();
    let err = e.core.join("1.2.3.4:30120 & calc", false).await.unwrap_err();
    assert_eq!(err.code, "core.invalid_target");
    assert!(rx.try_recv().is_err(), "no events");
    assert!(e.launcher.calls.lock().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn build_step_reads_server_hint() {
    struct Hint(u32);
    #[async_trait]
    impl PreflightStep for Hint {
        fn id(&self) -> &str {
            "servers.status"
        }
        fn order(&self) -> u16 {
            order::SERVER_STATUS
        }
        async fn run(&self, ctx: &PreflightCtx) -> Result<StepOutcome, ErrorPayload> {
            ctx.set_server(l911_core::preflight::ServerHint { required_build: Some(self.0), ..Default::default() });
            Ok(StepOutcome::Ok(None))
        }
    }
    let e = env();
    e.core.preflight.register(Arc::new(Hint(3258)));
    let r = e.core.launch(false).await.unwrap();
    assert!(r.steps.iter().any(|s| s.step == "core.build" && s.status == StepStatus::Ok));
    e.core.preflight.register(Arc::new(Hint(9999)));
    let r = e.core.launch(false).await.unwrap();
    let b = r.steps.iter().find(|s| s.step == "core.build").unwrap();
    assert_eq!((b.status, b.detail.as_deref()), (StepStatus::Warning, Some("build_not_supported:9999")));
    assert_eq!(e.core.preflight.steps().len(), 5, "same id replaces");
}

/// A step that waits until released (or forever), to cancel a run in the middle.
struct Slow {
    id: &'static str,
    order: u16,
    started: Arc<tokio::sync::Notify>,
}
#[async_trait]
impl PreflightStep for Slow {
    fn id(&self) -> &str {
        self.id
    }
    fn order(&self) -> u16 {
        self.order
    }
    async fn run(&self, _ctx: &PreflightCtx) -> Result<StepOutcome, ErrorPayload> {
        self.started.notify_one();
        std::future::pending::<()>().await;
        Ok(StepOutcome::Ok(None))
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_before_launch_rolls_back_and_never_launches() {
    let e = env();
    e.core.preflight.register(Arc::new(DisableModStep(e.mod_file.clone())));
    let started = Arc::new(tokio::sync::Notify::new());
    e.core.preflight.register(Arc::new(Slow { id: "repair.cache", order: order::CACHE, started: started.clone() }));
    assert!(!e.core.preflight.cancel(None), "nothing to cancel while idle");

    let core = e.core.clone();
    let run = tokio::spawn(async move { core.join("127.0.0.1:30120", false).await });
    tokio::time::timeout(Duration::from_secs(5), started.notified()).await.expect("slow step started");
    assert!(!e.mod_file.exists(), "mod moved aside before the slow step");
    let session = e.core.preflight.cancellable().expect("cancellable");
    assert!(!e.core.preflight.cancel(Some("pf-other")), "other session id is ignored");
    assert!(e.core.preflight.cancel(Some(&session)));

    let r = tokio::time::timeout(Duration::from_secs(5), run).await.expect("run ended").unwrap().unwrap();
    assert!(!r.ok);
    assert_eq!(r.error.as_ref().unwrap().code, "core.preflight_cancelled");
    assert_eq!(
        statuses(&r),
        vec![
            ("core.game_check".into(), StepStatus::Ok),
            ("core.build".into(), StepStatus::Skipped),
            ("mods.compat".into(), StepStatus::Ok),
            ("repair.cache".into(), StepStatus::RolledBack),
            ("mods.compat".into(), StepStatus::RolledBack),
            ("core.game_check".into(), StepStatus::RolledBack),
        ]
    );
    assert_eq!(fs::read(&e.mod_file).unwrap(), b"mod-content", "mod restored");
    assert!(e.core.journal.pending().is_empty());
    assert!(e.launcher.calls.lock().unwrap().is_empty(), "never launched");
    assert!(e.core.preflight.cancellable().is_none());
    assert!(!e.core.preflight.cancel(None));
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_is_refused_once_launch_started() {
    let e = env();
    let started = Arc::new(tokio::sync::Notify::new());
    // Stands in for the follow step: runs after the launch.
    e.core.preflight.register(Arc::new(Slow { id: "core.follow", order: order::FOLLOW, started: started.clone() }));
    let core = e.core.clone();
    let run = tokio::spawn(async move { core.join("127.0.0.1:30120", false).await });
    tokio::time::timeout(Duration::from_secs(5), started.notified()).await.expect("follow started");
    assert_eq!(e.launcher.calls.lock().unwrap().len(), 1, "launched");
    assert!(e.core.preflight.cancellable().is_none());
    assert!(!e.core.preflight.cancel(None), "too late to cancel");
    run.abort();
}
