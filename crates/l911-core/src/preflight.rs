//! Preflight pipeline (SYSTEM.md 1.5): what happens when the user presses PLAY.
//!
//! Steps are registered into [`Preflight`] (core registers its own; sections register theirs in
//! their plugin `setup`) and run in ascending [`PreflightStep::order`]. Spec slots ([`order`]):
//!
//! | order | step | owner |
//! |---|---|---|
//! | 10 | game check (`is_running`) | core |
//! | 20 | server status | servers |
//! | 30 | build available | core |
//! | 40 | mods compatibility (temporary disable) | mods |
//! | 50 | server profile | mods |
//! | 60 | light cache clean | repair |
//! | 70 | session tweaks | perf |
//! | 80 | launch `fivem://connect/…` | core |
//! | 90 | wait for `GameStarted` | core |
//!
//! Each step publishes `PreflightStep { running → ok|warning|skipped|failed }`.
//! - A **non-critical** step that errors is reported `skipped` (its own journal entries are reverted)
//!   and the pipeline continues.
//! - A **critical** step that errors aborts the run: every completed step is rolled back in reverse
//!   order (its `rollback()` + every journal entry it recorded) and reported `rolled_back`.
//! - When the game is already running (user confirmed joining from the running game), steps with
//!   `modifies_game_files() == true` are skipped.
//! - [`Preflight::cancel`] (the UI's Cancel) stops a run **before the launch step**: the step in flight
//!   is abandoned at its next `.await`, then it and every completed step are rolled back exactly like a
//!   critical failure (`rolled_back`), and the report's error is `core.preflight_cancelled`. Once the
//!   launch step has started, cancel is refused (`false`): FiveM is already on its way.
//!
//! Temporary changes must go through [`PreflightCtx::temp_change_files`] or [`PreflightCtx::journal`]
//! so they are undone after `GameExited` (and after a crash, on next start).

use crate::backup::Backup;
use crate::core::Core;
use crate::error::{CoreError, ErrorPayload};
use crate::events::{CoreEvent, PreflightStepEvent, StepStatus};
use crate::fsutil::now_ms;
use crate::launch::JoinTarget;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

/// Spec slots. Use values in between (e.g. 45) to run between two slots.
pub mod order {
    pub const GAME_CHECK: u16 = 10;
    pub const SERVER_STATUS: u16 = 20;
    pub const BUILD: u16 = 30;
    pub const MODS_COMPAT: u16 = 40;
    pub const PROFILE: u16 = 50;
    pub const CACHE: u16 = 60;
    pub const PERF: u16 = 70;
    pub const LAUNCH: u16 = 80;
    pub const FOLLOW: u16 = 90;
}

/// What the servers step learned about the target server; later steps read it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct ServerHint {
    pub server_key: Option<String>,
    pub server_name: Option<String>,
    pub endpoint: Option<String>,
    /// `sv_enforceGameBuild`
    pub required_build: Option<u32>,
    /// `sv_pureLevel`
    pub pure_level: Option<u8>,
}

/// Successful result of a step.
#[derive(Debug, Clone, PartialEq)]
pub enum StepOutcome {
    Ok(Option<String>),
    Warning(String),
    Skipped(String),
}

#[async_trait]
pub trait PreflightStep: Send + Sync {
    /// `<section>.<name>`, e.g. `servers.status`. Unique; registering the same id replaces the step.
    fn id(&self) -> &str;
    /// Position, see [`order`].
    fn order(&self) -> u16;
    /// `true`: a failure aborts PLAY and rolls back. `false` (default): a failure skips this step.
    fn critical(&self) -> bool {
        false
    }
    /// `true` if the step writes FiveM files: skipped when joining an already running game.
    fn modifies_game_files(&self) -> bool {
        false
    }
    async fn run(&self, ctx: &PreflightCtx) -> Result<StepOutcome, ErrorPayload>;
    /// Extra undo beyond the journal (in-memory state, etc.). Journal entries are reverted by core.
    async fn rollback(&self, _ctx: &PreflightCtx) -> Result<(), ErrorPayload> {
        Ok(())
    }
}

/// Shared state of one run, handed to every step.
pub struct PreflightCtx {
    pub session_id: String,
    pub target: Option<JoinTarget>,
    pub core: Arc<Core>,
    pub started_at: i64,
    allow_running: bool,
    game_already_running: AtomicBool,
    server: Mutex<ServerHint>,
    data: Mutex<serde_json::Map<String, serde_json::Value>>,
}

impl PreflightCtx {
    pub fn new(core: Arc<Core>, target: Option<JoinTarget>, allow_running: bool) -> Self {
        PreflightCtx {
            session_id: format!("pf-{}", uuid::Uuid::new_v4().simple()),
            target,
            core,
            started_at: now_ms(),
            allow_running,
            game_already_running: AtomicBool::new(false),
            server: Mutex::new(ServerHint::default()),
            data: Mutex::new(Default::default()),
        }
    }

    /// The user confirmed joining from the already running game.
    pub fn game_already_running(&self) -> bool {
        self.game_already_running.load(Ordering::SeqCst)
    }

    pub fn server(&self) -> ServerHint {
        self.server.lock().expect("ctx").clone()
    }

    pub fn set_server(&self, hint: ServerHint) {
        *self.server.lock().expect("ctx") = hint;
    }

    /// Free-form values shared between steps (`<section>.<key>` names, please).
    pub fn get(&self, key: &str) -> Option<serde_json::Value> {
        self.data.lock().expect("ctx").get(key).cloned()
    }

    pub fn set(&self, key: &str, value: serde_json::Value) {
        self.data.lock().expect("ctx").insert(key.to_string(), value);
    }

    /// Records an undo for this session + step (call **before** making the change).
    pub fn journal(&self, step: &str, kind: &str, description: &str, payload: serde_json::Value) -> Result<String, ErrorPayload> {
        Ok(self.core.journal.record(&self.session_id, Some(step), kind, description, payload)?)
    }

    /// Backs up `paths` and journals "restore this backup" for this session + step.
    /// After it returns, the step may modify those paths freely; they come back after the game exits.
    pub async fn temp_change_files(&self, step: &str, paths: Vec<PathBuf>, description: &str) -> Result<Backup, ErrorPayload> {
        self.core.game.ensure_not_running()?;
        let backup = self
            .core
            .backups
            .capture_async(paths, format!("preflight:{step}"), step.split('.').next().unwrap_or("core").to_string())
            .await?;
        self.core.journal.record_backup_restore(&self.session_id, Some(step), description, &backup.id, None)?;
        Ok(backup)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct StepReport {
    pub step: String,
    pub status: StepStatus,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PreflightReport {
    pub session_id: String,
    pub target: Option<String>,
    pub ok: bool,
    /// The critical failure, if any (e.g. `core.game_running` → ask the user, then retry with `allow_running`).
    pub error: Option<ErrorPayload>,
    pub steps: Vec<StepReport>,
    /// PID of the spawned `FiveM.exe`, when launched.
    pub launched_pid: Option<u32>,
}

#[derive(Default)]
pub struct Preflight {
    steps: RwLock<Vec<Arc<dyn PreflightStep>>>,
    busy: tokio::sync::Mutex<()>,
    /// Cancel switch of the current run (`None` when idle or once the launch step started).
    cancel: Mutex<Option<(String, tokio::sync::watch::Sender<bool>)>>,
}

/// Why a run stopped early.
enum Abort {
    Failed(ErrorPayload),
    Cancelled,
}

impl Preflight {
    /// Adds a step (replacing one with the same id).
    pub fn register(&self, step: Arc<dyn PreflightStep>) {
        let mut g = self.steps.write().expect("preflight steps");
        g.retain(|s| s.id() != step.id());
        g.push(step);
        g.sort_by_key(|s| s.order());
    }

    /// `(id, order)` of every registered step, in run order.
    pub fn steps(&self) -> Vec<(String, u16)> {
        self.steps.read().expect("preflight steps").iter().map(|s| (s.id().to_string(), s.order())).collect()
    }

    /// Session id of the run in progress, while it can still be cancelled.
    pub fn cancellable(&self) -> Option<String> {
        self.cancel.lock().expect("preflight cancel").as_ref().map(|(id, _)| id.clone())
    }

    /// Cancels the current run if it has not reached the launch step yet. `session_id = None`
    /// cancels whatever runs. Returns `true` if a cancel was signalled (the run then ends with
    /// `core.preflight_cancelled` after rolling back), `false` if nothing could be cancelled.
    pub fn cancel(&self, session_id: Option<&str>) -> bool {
        let g = self.cancel.lock().expect("preflight cancel");
        match g.as_ref() {
            Some((id, tx)) if session_id.is_none_or(|s| s == id) => {
                tracing::info!(session = %id, "preflight cancel requested");
                tx.send(true).is_ok()
            }
            _ => false,
        }
    }

    fn set_cancel(&self, v: Option<(String, tokio::sync::watch::Sender<bool>)>) {
        *self.cancel.lock().expect("preflight cancel") = v;
    }

    /// Undo a stopped run: the step that stopped it, then every completed step in reverse.
    async fn roll_back(ctx: &PreflightCtx, failed: &Arc<dyn PreflightStep>, done: &[Arc<dyn PreflightStep>], out: &mut Vec<StepReport>) {
        let _ = failed.rollback(ctx).await;
        ctx.core.journal.revert_step(&ctx.session_id, failed.id()).await;
        for prev in done.iter().rev() {
            let pid = prev.id().to_string();
            let r1 = prev.rollback(ctx).await;
            let r2 = ctx.core.journal.revert_step(&ctx.session_id, &pid).await;
            let detail = match (r1, r2.failed.is_empty()) {
                (Ok(()), true) => None,
                (Err(e), _) => Some(e.to_string()),
                (Ok(()), false) => Some(r2.failed[0].error.clone()),
            };
            Self::emit(ctx, &pid, StepStatus::RolledBack, detail, out);
        }
        // Anything recorded outside a step id.
        ctx.core.journal.revert_scope(&ctx.session_id).await;
    }

    fn emit(ctx: &PreflightCtx, step: &str, status: StepStatus, detail: Option<String>, out: &mut Vec<StepReport>) {
        ctx.core.events.publish(CoreEvent::PreflightStep(PreflightStepEvent {
            session_id: ctx.session_id.clone(),
            step: step.to_string(),
            status,
            detail: detail.clone(),
        }));
        if status != StepStatus::Running {
            out.push(StepReport { step: step.to_string(), status, detail });
        }
    }

    /// Runs every step. Only one run at a time (`core.preflight_busy`).
    pub async fn run(&self, ctx: &PreflightCtx) -> Result<PreflightReport, ErrorPayload> {
        let _busy = self.busy.try_lock().map_err(|_| CoreError::PreflightBusy)?;
        let (cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
        self.set_cancel(Some((ctx.session_id.clone(), cancel_tx)));
        let result = self.run_steps(ctx, cancel_rx).await;
        self.set_cancel(None);
        result
    }

    async fn run_steps(&self, ctx: &PreflightCtx, mut cancel: tokio::sync::watch::Receiver<bool>) -> Result<PreflightReport, ErrorPayload> {
        let steps: Vec<Arc<dyn PreflightStep>> = self.steps.read().expect("preflight steps").clone();
        let mut report = PreflightReport {
            session_id: ctx.session_id.clone(),
            target: ctx.target.as_ref().map(JoinTarget::as_target),
            ok: true,
            error: None,
            steps: Vec::new(),
            launched_pid: None,
        };
        let mut done: Vec<Arc<dyn PreflightStep>> = Vec::new();
        tracing::info!(session = %ctx.session_id, target = ?report.target, "preflight start");

        for step in steps {
            let id = step.id().to_string();
            let cancellable = step.order() < order::LAUNCH;
            if !cancellable {
                // From here on FiveM is being started: Cancel no longer applies.
                self.set_cancel(None);
            }
            if ctx.game_already_running() && step.modifies_game_files() {
                Self::emit(ctx, &id, StepStatus::Skipped, Some("game_running".into()), &mut report.steps);
                continue;
            }
            let abort = if cancellable && *cancel.borrow() {
                Some(Abort::Cancelled)
            } else {
                Self::emit(ctx, &id, StepStatus::Running, None, &mut report.steps);
                let outcome = if cancellable {
                    tokio::select! {
                        r = step.run(ctx) => Some(r),
                        _ = async {
                            // A dropped sender is not a cancel: keep waiting for the step.
                            if cancel.wait_for(|c| *c).await.is_err() {
                                std::future::pending::<()>().await;
                            }
                        } => None,
                    }
                } else {
                    Some(step.run(ctx).await)
                };
                match outcome {
                    None => Some(Abort::Cancelled),
                    Some(Ok(StepOutcome::Ok(d))) => {
                        Self::emit(ctx, &id, StepStatus::Ok, d, &mut report.steps);
                        done.push(step.clone());
                        None
                    }
                    Some(Ok(StepOutcome::Warning(d))) => {
                        Self::emit(ctx, &id, StepStatus::Warning, Some(d), &mut report.steps);
                        done.push(step.clone());
                        None
                    }
                    Some(Ok(StepOutcome::Skipped(d))) => {
                        Self::emit(ctx, &id, StepStatus::Skipped, Some(d), &mut report.steps);
                        None
                    }
                    Some(Err(err)) if !step.critical() => {
                        tracing::warn!(step = %id, %err, "preflight step failed, skipping");
                        let _ = step.rollback(ctx).await;
                        ctx.core.journal.revert_step(&ctx.session_id, &id).await;
                        Self::emit(ctx, &id, StepStatus::Skipped, Some(err.to_string()), &mut report.steps);
                        None
                    }
                    Some(Err(err)) => Some(Abort::Failed(err)),
                }
            };
            let Some(abort) = abort else { continue };
            let err = match abort {
                Abort::Failed(err) => {
                    tracing::error!(step = %id, %err, "critical preflight step failed, rolling back");
                    Self::emit(ctx, &id, StepStatus::Failed, Some(err.to_string()), &mut report.steps);
                    err
                }
                Abort::Cancelled => {
                    tracing::info!(step = %id, "preflight cancelled, rolling back");
                    Self::emit(ctx, &id, StepStatus::RolledBack, Some("cancelled".into()), &mut report.steps);
                    CoreError::PreflightCancelled.into()
                }
            };
            Self::roll_back(ctx, &step, &done, &mut report.steps).await;
            report.ok = false;
            report.error = Some(err);
            break;
        }
        report.launched_pid = ctx.get("core.launched_pid").and_then(|v| v.as_u64()).map(|v| v as u32);
        tracing::info!(session = %ctx.session_id, ok = report.ok, "preflight end");
        Ok(report)
    }
}

// ---------- core steps ----------

/// 1. Game check (critical).
pub struct GameCheckStep;

#[async_trait]
impl PreflightStep for GameCheckStep {
    fn id(&self) -> &str {
        "core.game_check"
    }
    fn order(&self) -> u16 {
        order::GAME_CHECK
    }
    fn critical(&self) -> bool {
        true
    }
    async fn run(&self, ctx: &PreflightCtx) -> Result<StepOutcome, ErrorPayload> {
        if !ctx.core.game.is_running() {
            return Ok(StepOutcome::Ok(None));
        }
        if ctx.allow_running {
            ctx.game_already_running.store(true, Ordering::SeqCst);
            return Ok(StepOutcome::Warning("joining_running_game".into()));
        }
        Err(CoreError::GameRunning.into())
    }
}

/// 3. Required build supported by the installed FiveM (findings §2: we can only know "supported").
pub struct BuildStep;

#[async_trait]
impl PreflightStep for BuildStep {
    fn id(&self) -> &str {
        "core.build"
    }
    fn order(&self) -> u16 {
        order::BUILD
    }
    async fn run(&self, ctx: &PreflightCtx) -> Result<StepOutcome, ErrorPayload> {
        let Some(build) = ctx.server().required_build else {
            return Ok(StepOutcome::Skipped("no_required_build".into()));
        };
        let paths = ctx.core.require_paths()?;
        if paths.builds.contains(&build) {
            Ok(StepOutcome::Ok(Some(format!("build:{build}"))))
        } else {
            Ok(StepOutcome::Warning(format!("build_not_supported:{build}")))
        }
    }
}

/// 8. Launch FiveM (critical).
pub struct LaunchStep;

#[async_trait]
impl PreflightStep for LaunchStep {
    fn id(&self) -> &str {
        "core.launch"
    }
    fn order(&self) -> u16 {
        order::LAUNCH
    }
    fn critical(&self) -> bool {
        true
    }
    async fn run(&self, ctx: &PreflightCtx) -> Result<StepOutcome, ErrorPayload> {
        let args: Vec<String> = match &ctx.target {
            Some(t) => vec![t.connect_uri()],
            None if ctx.game_already_running() => return Ok(StepOutcome::Skipped("already_running".into())),
            None => vec![],
        };
        let paths = ctx.core.require_paths()?;
        let pid = ctx.core.launcher().spawn(&paths.fivem_exe, &args)?;
        ctx.core.game.mark_launching();
        if pid != 0 {
            ctx.set("core.launched_pid", serde_json::json!(pid));
            return Ok(StepOutcome::Ok(Some(format!("pid:{pid}"))));
        }
        Ok(StepOutcome::Ok(Some("via_shell".into())))
    }
}

/// 9. Wait for the game process.
pub struct FollowStep;

#[async_trait]
impl PreflightStep for FollowStep {
    fn id(&self) -> &str {
        "core.follow"
    }
    fn order(&self) -> u16 {
        order::FOLLOW
    }
    async fn run(&self, ctx: &PreflightCtx) -> Result<StepOutcome, ErrorPayload> {
        if ctx.game_already_running() {
            return Ok(StepOutcome::Skipped("already_running".into()));
        }
        let timeout = Duration::from_secs(ctx.core.app_settings().follow_timeout_s.max(1) as u64);
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            let s = ctx.core.game.status();
            if s.game_pid.is_some() {
                return Ok(StepOutcome::Ok(s.build.map(|b| format!("build:{b}"))));
            }
            if tokio::time::Instant::now() >= deadline {
                return Ok(StepOutcome::Warning("game_not_started_in_time".into()));
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }
}
