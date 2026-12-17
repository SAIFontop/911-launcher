//! The repair section's state: last scans, confirmation tokens, events, the preflight cache step.

use crate::cache;
use crate::checks::{self, NetProbe, ScanCtx};
use crate::config::SchemaKey;
use crate::fixes::{self, FixCtx};
use crate::model::{
    CacheInfo, CacheLevel, FixKind, FixOutcome, FixPlan, LastCrash, OutcomeStatus, Progress, RepairStatus, ScanKind, ScanReport,
};
use crate::probe::SystemProbe;
use crate::rules::ConflictRules;
use crate::settings::RepairSettings;
use l911_core::events::{CoreEvent, EndpointKind, ModChangeKind};
use l911_core::preflight::order;
use l911_core::{async_trait, Core, ErrorPayload, PreflightCtx, PreflightStep, StepOutcome};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::hash::{BuildHasher, Hasher};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// A plan's token is valid this long.
pub const TOKEN_TTL: Duration = Duration::from_secs(10 * 60);

pub const UI_PROGRESS: &str = "repair://progress";
pub const UI_SCANNED: &str = "repair://scanned";

pub type Emit = Arc<dyn Fn(&str, serde_json::Value) + Send + Sync>;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Persisted {
    last_quick: Option<ScanReport>,
    last_full: Option<ScanReport>,
    last_endpoint: Option<String>,
    last_crash: Option<LastCrash>,
    reset_backup_id: Option<String>,
}

pub struct RepairService {
    pub core: Arc<Core>,
    pub probe: Arc<dyn SystemProbe>,
    pub net: Arc<dyn NetProbe>,
    pub rules: Arc<ConflictRules>,
    pub schema: Arc<Vec<SchemaKey>>,
    emit: Emit,
    tokens: Mutex<HashMap<String, (String, Instant)>>,
    state: Mutex<Persisted>,
    state_file: PathBuf,
    scanning: AtomicBool,
    /// One change at a time.
    busy: tokio::sync::Mutex<()>,
}

fn err(code: &str, detail: impl ToString) -> ErrorPayload {
    ErrorPayload::new(code, Some(detail.to_string()))
}

impl RepairService {
    pub fn new(core: Arc<Core>, probe: Arc<dyn SystemProbe>, net: Arc<dyn NetProbe>, rules: ConflictRules, emit: Emit) -> Arc<Self> {
        let state_file = core.dirs.state.join("repair.json");
        let state = std::fs::read(&state_file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Arc::new(RepairService {
            core,
            probe,
            net,
            rules: Arc::new(rules),
            schema: Arc::new(crate::config::schema()),
            emit,
            tokens: Mutex::new(HashMap::new()),
            state: Mutex::new(state),
            state_file,
            scanning: AtomicBool::new(false),
            busy: tokio::sync::Mutex::new(()),
        })
    }

    fn save(&self) {
        let s = self.state.lock().expect("state").clone();
        if let Err(e) = l911_core::fsutil::write_json_atomic(&self.state_file, &s) {
            tracing::warn!(%e, "repair: state not saved");
        }
    }

    pub fn settings(&self) -> RepairSettings {
        self.core.settings.load::<RepairSettings>().unwrap_or_default()
    }

    fn progress_fn(&self) -> Arc<dyn Fn(Progress) + Send + Sync> {
        let emit = self.emit.clone();
        Arc::new(move |p: Progress| emit(UI_PROGRESS, serde_json::to_value(&p).unwrap_or_default()))
    }

    fn fix_ctx(&self) -> FixCtx {
        FixCtx { core: self.core.clone(), probe: self.probe.clone(), schema: self.schema.clone(), progress: self.progress_fn() }
    }

    pub fn status(&self) -> RepairStatus {
        let s = self.state.lock().expect("state");
        RepairStatus {
            game_running: self.core.is_running(),
            fivem_found: self.core.paths().is_ok(),
            scanning: self.scanning.load(Ordering::SeqCst),
            last_quick: s.last_quick.clone(),
            last_full: s.last_full.clone(),
            last_crash: s.last_crash.clone(),
            reset_backup_id: s.reset_backup_id.clone(),
        }
    }

    pub fn last_scan(&self) -> Option<ScanReport> {
        let s = self.state.lock().expect("state");
        match (&s.last_quick, &s.last_full) {
            (Some(q), Some(f)) => Some(if q.finished_at > f.finished_at { q.clone() } else { f.clone() }),
            (q, f) => q.clone().or_else(|| f.clone()),
        }
    }

    // ---------------------------------------------------------------- scans

    pub async fn scan(&self, kind: ScanKind, endpoint: Option<String>) -> ScanReport {
        self.scanning.store(true, Ordering::SeqCst);
        let endpoint = endpoint.filter(|e| checks::parse_endpoint(e).is_some()).or_else(|| self.state.lock().expect("state").last_endpoint.clone());
        let probe = self.probe.clone();
        let gta_candidates = tokio::task::spawn_blocking(move || probe.gta_install_candidates()).await.unwrap_or_default();
        let ctx = Arc::new(ScanCtx {
            paths: self.core.paths(),
            probe: self.probe.clone(),
            net: self.net.clone(),
            rules: self.rules.clone(),
            schema: self.schema.clone(),
            settings: self.settings(),
            deep: kind == ScanKind::Full,
            game_running: self.core.is_running(),
            endpoint,
            now: SystemTime::now(),
            gta_candidates,
        });
        let report = checks::run_scan(kind, ctx, self.progress_fn()).await;
        {
            let mut s = self.state.lock().expect("state");
            match kind {
                ScanKind::Quick => s.last_quick = Some(report.clone()),
                ScanKind::Full => s.last_full = Some(report.clone()),
            }
        }
        self.save();
        self.scanning.store(false, Ordering::SeqCst);
        (self.emit)(UI_SCANNED, serde_json::to_value(&report).unwrap_or_default());
        report
    }

    // ---------------------------------------------------------------- fixes

    fn new_token(&self, fix_id: &str) -> String {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_nanos());
        h.write(fix_id.as_bytes());
        let token = format!("{:016x}", h.finish());
        let mut t = self.tokens.lock().expect("tokens");
        t.retain(|_, (_, at)| at.elapsed() < TOKEN_TTL);
        t.insert(token.clone(), (fix_id.to_string(), Instant::now()));
        token
    }

    /// Consumes `token` if it was issued for `fix_id` and is still fresh.
    fn take_token(&self, fix_id: &str, token: Option<&str>) -> bool {
        let Some(token) = token else { return false };
        let mut t = self.tokens.lock().expect("tokens");
        match t.remove(token) {
            Some((id, at)) => id == fix_id && at.elapsed() < TOKEN_TTL,
            None => false,
        }
    }

    fn plan_blocking(&self, fix_id: &str) -> Result<FixPlan, ErrorPayload> {
        let ctx = self.fix_ctx();
        if fix_id == "all" {
            let mut all = FixPlan {
                fix_id: "all".into(),
                kind: FixKind::Run,
                token: None,
                changes: vec![],
                reversible: true,
                needs_game_closed: true,
                game_running: self.core.is_running(),
                can_apply: false,
                blocked: None,
                route: None,
                link: None,
                notes: vec![],
                total_bytes: 0,
                total_files: 0,
                includes: vec![],
            };
            // Only what the last scans flagged.
            let flagged: Vec<String> = {
                let s = self.state.lock().expect("state");
                [&s.last_quick, &s.last_full].into_iter().flatten().flat_map(|r| r.results.iter().flat_map(|c| c.fixes.clone())).collect()
            };
            for id in fixes::FIX_ALL.iter().filter(|id| flagged.iter().any(|f| f == *id)) {
                let p = fixes::plan(&ctx, id)?;
                if p.blocked.as_deref() == Some("game_running") || p.can_apply {
                    all.changes.extend(p.changes);
                    all.total_bytes += p.total_bytes;
                    all.total_files += p.total_files;
                    all.includes.push(id.to_string());
                }
            }
            all.blocked = if all.includes.is_empty() {
                Some("nothing_to_do".into())
            } else if all.game_running {
                Some("game_running".into())
            } else {
                None
            };
            all.can_apply = all.blocked.is_none();
            return Ok(all);
        }
        fixes::plan(&ctx, fix_id)
    }

    pub async fn plan(self: &Arc<Self>, fix_id: String) -> Result<FixPlan, ErrorPayload> {
        let me = self.clone();
        let id = fix_id.clone();
        let mut p = tokio::task::spawn_blocking(move || me.plan_blocking(&id)).await.map_err(|e| err("repair.internal", e))??;
        if p.kind == FixKind::Run && p.can_apply {
            p.token = Some(self.new_token(&fix_id));
        }
        Ok(p)
    }

    /// The shared command (`plugin:l911-repair|fix`): runs a fix repair owns once confirmed,
    /// otherwise says where to go or what to do. Never changes anything without a valid token.
    pub async fn fix(self: &Arc<Self>, fix_id: String, token: Option<String>) -> Result<FixOutcome, ErrorPayload> {
        let info = fixes::catalogue(&fix_id).ok_or_else(|| err("repair.unknown_fix", &fix_id))?;
        match info.kind {
            FixKind::Route => {
                return Ok(FixOutcome { route: info.route.map(str::to_string), ..FixOutcome::empty(&fix_id, OutcomeStatus::Route) });
            }
            FixKind::Guidance => {
                let p = self.plan(fix_id.clone()).await?;
                return Ok(FixOutcome { link: p.link, notes: p.notes, ..FixOutcome::empty(&fix_id, OutcomeStatus::Guidance) });
            }
            FixKind::Run => {}
        }
        if !self.take_token(&fix_id, token.as_deref()) {
            let plan = self.plan(fix_id.clone()).await?;
            return Ok(FixOutcome { plan: Some(plan), ..FixOutcome::empty(&fix_id, OutcomeStatus::NeedsConfirm) });
        }
        let _busy = self.busy.lock().await;
        let me = self.clone();
        let id = fix_id.clone();
        let outcome = tokio::task::spawn_blocking(move || fixes::apply(&me.fix_ctx(), &id)).await.map_err(|e| err("repair.internal", e))??;
        if fix_id == "repair.reset_everything" {
            self.state.lock().expect("state").reset_backup_id = outcome.backup_id.clone();
            self.save();
        }
        tracing::info!(fix = %fix_id, status = ?outcome.status, files = outcome.changed_files, "repair: fix applied");
        Ok(outcome)
    }

    pub async fn fix_all(self: &Arc<Self>, token: Option<String>) -> Result<Vec<FixOutcome>, ErrorPayload> {
        if !self.take_token("all", token.as_deref()) {
            let plan = self.plan("all".into()).await?;
            return Ok(vec![FixOutcome { plan: Some(plan), ..FixOutcome::empty("all", OutcomeStatus::NeedsConfirm) }]);
        }
        let plan = {
            let me = self.clone();
            tokio::task::spawn_blocking(move || me.plan_blocking("all")).await.map_err(|e| err("repair.internal", e))??
        };
        let mut out = Vec::new();
        for id in plan.includes {
            let token = self.new_token(&id);
            match self.fix(id.clone(), Some(token)).await {
                Ok(o) => out.push(o),
                Err(e) => out.push(FixOutcome { errors: vec![e.detail.unwrap_or(e.code)], ..FixOutcome::empty(&id, OutcomeStatus::Failed) }),
            }
        }
        Ok(out)
    }

    /// Light folders only unless `full` (the full measure walks ~17k files: ~3 s on the test PC).
    pub async fn cache_info(&self, full: bool) -> Result<CacheInfo, ErrorPayload> {
        let paths = self.core.require_paths()?;
        let limit = self.settings().cache_limit_mb.saturating_mul(1024 * 1024);
        let mut info = tokio::task::spawn_blocking(move || cache::info(&paths.data_dir(), !full)).await.map_err(|e| err("repair.internal", e))?;
        info.limit_bytes = limit;
        Ok(info)
    }

    /// Restores a backup repair took (`source == "repair"`).
    pub async fn undo(&self, backup_id: String) -> Result<FixOutcome, ErrorPayload> {
        let b = self.core.backups.get(&backup_id)?;
        if b.source != "repair" {
            return Err(err("repair.not_ours", backup_id));
        }
        let _busy = self.busy.lock().await;
        let r = self.core.backups.restore_async(backup_id.clone(), None).await?;
        let was_reset = b.pinned_by.iter().any(|p| p == fixes::RESET_PIN);
        if was_reset {
            let _ = self.core.backups.unpin(&backup_id, fixes::RESET_PIN);
            self.core.events.publish(CoreEvent::ModChanged { mod_id: "*".into(), kind: ModChangeKind::Restored, backup_id: Some(backup_id.clone()) });
            let mut s = self.state.lock().expect("state");
            if s.reset_backup_id.as_deref() == Some(&backup_id) {
                s.reset_backup_id = None;
            }
        }
        self.save();
        let _ = self.core.rediscover_paths();
        self.core.events.publish(CoreEvent::RepairCompleted { fix_id: "undo".into(), ok: true, detail: Some(backup_id.clone()) });
        Ok(FixOutcome {
            backup_id: Some(r.pre_restore_backup_id),
            changed_files: r.written + r.deleted,
            ..FixOutcome::empty("undo", OutcomeStatus::Done)
        })
    }

    pub fn on_event(&self, ev: &CoreEvent) {
        match ev {
            CoreEvent::ServerConnected { endpoint, endpoint_kind: EndpointKind::Direct, .. } if checks::parse_endpoint(endpoint).is_some() => {
                self.state.lock().expect("state").last_endpoint = Some(endpoint.clone());
                self.save();
            }
            CoreEvent::CrashDetected { crash_id, summary, at, .. } => {
                self.state.lock().expect("state").last_crash = Some(LastCrash { crash_id: crash_id.clone(), summary: summary.clone(), at: *at });
                self.save();
            }
            _ => {}
        }
    }
}

/// Preflight step 6 (SYSTEM.md 1.5): over the cache limit → light clean if the user turned it on,
/// otherwise a warning on the PLAY button (the cache is not backed up).
pub struct CacheStep(pub Arc<Core>);

#[async_trait]
impl PreflightStep for CacheStep {
    fn id(&self) -> &str {
        "repair.cache"
    }
    fn order(&self) -> u16 {
        order::CACHE
    }
    fn modifies_game_files(&self) -> bool {
        true
    }
    async fn run(&self, _ctx: &PreflightCtx) -> Result<StepOutcome, ErrorPayload> {
        let core = self.0.clone();
        let settings = core.settings.load::<RepairSettings>().unwrap_or_default();
        let paths = core.require_paths()?;
        let data = paths.data_dir();
        let info = tokio::task::spawn_blocking({
            let d = data.clone();
            move || cache::info(&d, true)
        })
        .await
        .map_err(|e| err("repair.internal", e))?;
        let limit = settings.cache_limit_mb << 20;
        if info.light_bytes <= limit {
            return Ok(StepOutcome::Ok(Some(format!("cache {} MB", info.light_bytes >> 20))));
        }
        if !settings.preflight_auto_clean {
            return Ok(StepOutcome::Warning(format!("cache {} MB over {} MB", info.light_bytes >> 20, settings.cache_limit_mb)));
        }
        core.ensure_can_write()?;
        let r = tokio::task::spawn_blocking(move || cache::clean(&data, CacheLevel::Light)).await.map_err(|e| err("repair.internal", e))?;
        core.events.publish(CoreEvent::RepairCompleted { fix_id: "repair.cache_clean_light".into(), ok: r.failed.is_empty(), detail: Some("preflight".into()) });
        Ok(StepOutcome::Ok(Some(format!("cleaned {} MB", r.freed_bytes >> 20))))
    }
}
