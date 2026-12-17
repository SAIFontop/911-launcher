//! [`Core`]: the one object that holds every shared service. The app creates it once, `manage`s it
//! as `Arc<Core>` **before** registering section plugins, so each plugin's `setup` can reach it
//! (see `l911_core::tauri_glue::CoreExt`).

use crate::backup::BackupStore;
use crate::error::{CoreError, ErrorPayload, Result};
use crate::events::{EventBus, NotifyLevel};
use crate::fivem_update::UpdateMonitor;
use crate::game::{GameStatus, GameWatcher, ProcessSource, SysinfoSource, POLL_INTERVAL};
use crate::helper::{HelperClient, HelperLaunch};
use crate::journal::{Journal, RevertReport};
use crate::net::LivePing;
use crate::launch::{JoinTarget, Launcher, ProcessLauncher};
use crate::paths::{AppDirs, FiveMPaths, PathRoots};
use crate::preflight::{BuildStep, FollowStep, GameCheckStep, LaunchStep, Preflight, PreflightCtx, PreflightReport};
use crate::services::spawn_supervised;
use crate::settings::{AppSettings, SettingsStore};
use crate::events::CoreEvent;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

pub type ProcessSourceFactory = Arc<dyn Fn() -> Box<dyn ProcessSource> + Send + Sync>;

/// How long after a join core waits for FiveM to appear before reverting the session's changes.
pub const SESSION_START_GRACE: Duration = Duration::from_secs(120);

pub struct CoreConfig {
    pub dirs: AppDirs,
    /// `None` = real discovery (environment + registry fallback). `Some` = fixed roots (tests).
    pub path_roots: Option<PathRoots>,
    pub launcher: Arc<dyn Launcher>,
    pub process_source: ProcessSourceFactory,
    pub helper_exe: PathBuf,
    pub helper_launch: HelperLaunch,
}

impl CoreConfig {
    /// Production config: `%LOCALAPPDATA%\911Launcher`, real processes, elevated helper.
    pub fn production() -> Result<Self> {
        let root = AppDirs::default_root().ok_or_else(|| CoreError::Other("LOCALAPPDATA is not set".into()))?;
        Ok(Self::with_root(root))
    }

    pub fn with_root(root: PathBuf) -> Self {
        CoreConfig {
            dirs: AppDirs::new(root),
            path_roots: None,
            launcher: Arc::new(ProcessLauncher),
            process_source: Arc::new(|| Box::new(SysinfoSource::new())),
            helper_exe: HelperClient::default_exe(),
            helper_launch: HelperLaunch::Elevated,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PreflightStepInfo {
    pub id: String,
    pub order: u16,
}

/// Everything the UI needs to draw the READY panel.
#[derive(Debug, Clone, Serialize, Type)]
pub struct CoreStatus {
    pub version: String,
    pub dirs: AppDirs,
    pub paths: Option<FiveMPaths>,
    pub paths_error: Option<ErrorPayload>,
    pub game: GameStatus,
    pub journal_pending: u32,
    pub preflight_steps: Vec<PreflightStepInfo>,
}

pub struct Core {
    pub dirs: AppDirs,
    pub events: EventBus,
    pub game: GameWatcher,
    pub backups: BackupStore,
    pub journal: Journal,
    pub settings: SettingsStore,
    pub preflight: Preflight,
    pub helper: HelperClient,
    /// Latency to the connected server (written by servers, read by perf for `PerfSample`).
    pub ping: LivePing,
    paths: RwLock<std::result::Result<FiveMPaths, ErrorPayload>>,
    path_roots: Option<PathRoots>,
    launcher: Arc<dyn Launcher>,
    process_source: ProcessSourceFactory,
    update_monitor: UpdateMonitor,
    services_started: AtomicBool,
    recovery_pending: AtomicBool,
}

impl Core {
    /// Synchronous construction: directories, stores, settings, path discovery, built-in steps.
    /// Starts nothing in the background (see [`Core::start_services`]) and does **not** replay the
    /// journal (see [`Core::recover`], which must run after plugins registered their undo handlers).
    pub fn new(cfg: CoreConfig) -> Result<Arc<Core>> {
        cfg.dirs.ensure()?;
        let events = EventBus::new();
        let game = GameWatcher::new(events.clone());
        let backups = BackupStore::open(&cfg.dirs.backups, Some(game.clone()), Some(events.clone()))?;
        let journal = Journal::open(&cfg.dirs.journal_file())?;
        journal.register_backup_undo(backups.clone());
        let settings = SettingsStore::new(&cfg.dirs.settings);
        let preflight = Preflight::default();
        preflight.register(Arc::new(GameCheckStep));
        preflight.register(Arc::new(BuildStep));
        preflight.register(Arc::new(LaunchStep));
        preflight.register(Arc::new(FollowStep));

        let core = Core {
            update_monitor: UpdateMonitor::new(&cfg.dirs.state),
            helper: HelperClient::new(cfg.helper_exe, cfg.helper_launch),
            dirs: cfg.dirs,
            events,
            game,
            backups,
            journal,
            settings,
            preflight,
            ping: LivePing::default(),
            paths: RwLock::new(Err(CoreError::FiveMNotFound("not discovered yet".into()).into())),
            path_roots: cfg.path_roots,
            launcher: cfg.launcher,
            process_source: cfg.process_source,
            services_started: AtomicBool::new(false),
            recovery_pending: AtomicBool::new(false),
        };
        let _ = core.rediscover_paths();
        Ok(Arc::new(core))
    }

    // ---------- paths & settings ----------

    /// Last discovery result (cheap clone).
    pub fn paths(&self) -> std::result::Result<FiveMPaths, ErrorPayload> {
        self.paths.read().expect("paths").clone()
    }

    /// The paths, or `core.fivem_not_found`.
    pub fn require_paths(&self) -> Result<FiveMPaths> {
        self.paths().map_err(|e| CoreError::FiveMNotFound(e.detail.unwrap_or_default()))
    }

    /// Re-runs discovery with the current overrides from `settings/app.json`.
    pub fn rediscover_paths(&self) -> std::result::Result<FiveMPaths, ErrorPayload> {
        let overrides = self.app_settings().paths;
        let found = match &self.path_roots {
            Some(roots) => FiveMPaths::from_roots(roots, &overrides),
            None => FiveMPaths::discover(&overrides),
        }
        .map_err(ErrorPayload::from);
        match &found {
            Ok(p) => tracing::info!(fivem_app = %p.fivem_app.display(), builds = p.builds.len(), "FiveM found"),
            Err(e) => tracing::warn!(%e, "FiveM not found"),
        }
        *self.paths.write().expect("paths") = found.clone();
        found
    }

    /// `settings/app.json` (defaults when missing or unreadable).
    pub fn app_settings(&self) -> AppSettings {
        self.settings.load::<AppSettings>().unwrap_or_else(|e| {
            tracing::warn!(%e, "app settings unreadable, using defaults");
            AppSettings::default()
        })
    }

    pub fn launcher(&self) -> &dyn Launcher {
        self.launcher.as_ref()
    }

    // ---------- guards ----------

    /// Launcher or game running.
    pub fn is_running(&self) -> bool {
        self.game.is_running()
    }

    /// Call right before writing to any FiveM file: fails with `core.game_running`.
    pub fn ensure_can_write(&self) -> Result<()> {
        self.game.ensure_not_running()
    }

    pub fn status(&self) -> CoreStatus {
        let paths = self.paths();
        CoreStatus {
            version: crate::VERSION.to_string(),
            dirs: self.dirs.clone(),
            paths_error: paths.as_ref().err().cloned(),
            paths: paths.ok(),
            game: self.game.status(),
            journal_pending: self.journal.pending().len() as u32,
            preflight_steps: self.preflight.steps().into_iter().map(|(id, order)| PreflightStepInfo { id, order }).collect(),
        }
    }

    // ---------- lifecycle ----------

    /// Startup crash recovery: undoes every journal entry left by a previous run.
    /// Call once, after all plugins registered their undo handlers. Entries that cannot be undone
    /// now (e.g. the game is running) are retried the next time FiveM closes.
    pub async fn recover(&self) -> RevertReport {
        if self.journal.pending().is_empty() {
            return RevertReport::default();
        }
        let r = self.journal.revert_all().await;
        if !r.failed.is_empty() {
            self.recovery_pending.store(true, Ordering::SeqCst);
            self.events.notify(NotifyLevel::Warning, "journal_recovery_incomplete", format!("{} change(s) could not be undone yet", r.failed.len()));
        } else if r.reverted > 0 {
            self.events.notify(NotifyLevel::Info, "journal_recovered", format!("{} temporary change(s) undone", r.reverted));
        }
        r
    }

    /// Starts the background services (idempotent): GameWatcher, FiveM-update watch, backup gc.
    pub fn start_services(self: &Arc<Self>) {
        if self.services_started.swap(true, Ordering::SeqCst) {
            return;
        }
        let core = self.clone();
        spawn_supervised("game_watcher", self.events.clone(), move || {
            let w = core.game.clone();
            let src = (core.process_source)();
            async move { w.run(src, POLL_INTERVAL).await }
        });
        let core = self.clone();
        spawn_supervised("fivem_update_watch", self.events.clone(), move || {
            let core = core.clone();
            async move { core.fivem_update_watch().await }
        });
        let core = self.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_secs(30)).await;
            let policy = core.app_settings().backup_retention;
            if let Err(e) = core.backups.gc_async(policy).await {
                tracing::warn!(%e, "backup gc failed");
            }
        });
    }

    async fn fivem_update_watch(self: Arc<Self>) {
        let mut rx = self.game.subscribe_running();
        // Let the watcher take its first snapshot.
        tokio::time::sleep(POLL_INTERVAL * 3).await;
        if !self.game.is_running() {
            self.check_fivem_update().await;
        }
        loop {
            if rx.changed().await.is_err() {
                return;
            }
            let running = *rx.borrow_and_update();
            if !running {
                self.check_fivem_update().await;
                if self.recovery_pending.swap(false, Ordering::SeqCst) {
                    let _ = self.recover().await;
                }
            }
        }
    }

    /// Compares FiveM's fingerprint with the stored one; publishes `FiveMUpdated` on change.
    pub async fn check_fivem_update(&self) -> Option<CoreEvent> {
        let paths = self.paths().ok()?;
        let monitor = self.update_monitor.clone();
        let res = tokio::task::spawn_blocking(move || monitor.check(&paths)).await;
        match res {
            Ok(Ok(Some(ev))) => {
                tracing::info!(?ev, "FiveM was updated");
                let _ = self.rediscover_paths();
                self.events.publish(ev.clone());
                Some(ev)
            }
            Ok(Ok(None)) => None,
            Ok(Err(e)) => {
                tracing::warn!(%e, "FiveM fingerprint failed");
                None
            }
            Err(e) => {
                tracing::warn!(%e, "FiveM fingerprint task failed");
                None
            }
        }
    }

    /// PLAY with a server: validates `target`, publishes `JoinRequested`, runs the preflight pipeline.
    /// `allow_running`: the user confirmed joining from the already running game.
    pub async fn join(self: &Arc<Self>, target: &str, allow_running: bool) -> std::result::Result<PreflightReport, ErrorPayload> {
        let target = JoinTarget::parse(target)?;
        self.events.publish(CoreEvent::JoinRequested { target: target.as_target() });
        self.run_preflight(Some(target), allow_running).await
    }

    /// PLAY without a server (opens FiveM). Still goes through the pipeline.
    pub async fn launch(self: &Arc<Self>, allow_running: bool) -> std::result::Result<PreflightReport, ErrorPayload> {
        self.run_preflight(None, allow_running).await
    }

    async fn run_preflight(self: &Arc<Self>, target: Option<JoinTarget>, allow_running: bool) -> std::result::Result<PreflightReport, ErrorPayload> {
        let ctx = PreflightCtx::new(self.clone(), target, allow_running);
        let report = self.preflight.run(&ctx).await?;
        if report.ok {
            self.follow_session(ctx.session_id.clone());
        }
        Ok(report)
    }

    /// After a successful PLAY: once FiveM has run and closed (or never showed up), undo the session's
    /// temporary changes.
    fn follow_session(self: &Arc<Self>, session_id: String) {
        let core = self.clone();
        tauri::async_runtime::spawn(async move {
            let mut rx = core.game.subscribe_running();
            let appeared = tokio::time::timeout(SESSION_START_GRACE, async {
                loop {
                    if *rx.borrow_and_update() {
                        return true;
                    }
                    if rx.changed().await.is_err() {
                        return false;
                    }
                }
            })
            .await
            .unwrap_or(false);
            if appeared {
                loop {
                    if !*rx.borrow_and_update() || rx.changed().await.is_err() {
                        break;
                    }
                }
            }
            if !core.journal.has_pending(&session_id) {
                return;
            }
            let r = core.journal.revert_scope(&session_id).await;
            tracing::info!(session = %session_id, reverted = r.reverted, failed = r.failed.len(), "session changes reverted");
            if !r.failed.is_empty() {
                core.recovery_pending.store(true, Ordering::SeqCst);
                core.events.notify(NotifyLevel::Warning, "session_revert_incomplete", format!("{} change(s) could not be undone", r.failed.len()));
            }
        });
    }

    /// Shutdown: undo pending temporary changes (if FiveM is closed) and stop the helper.
    pub async fn shutdown(&self) -> RevertReport {
        let r = if self.game.is_running() || self.journal.pending().is_empty() {
            RevertReport::default()
        } else {
            self.journal.revert_all().await
        };
        self.helper.shutdown().await;
        r
    }
}
