//! Types shared by the engine, the fixes and the UI (`ipc.gen.ts`).

use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::BTreeMap;

/// Ordered from harmless to blocking; the UI groups results by it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Ok,
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum CheckCategory {
    Fivem,
    Gta,
    Config,
    Mods,
    Cache,
    System,
    Network,
}

/// `light` checks run at start-up and before every join (< 1 s together); `heavy` only on demand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum CheckCost {
    Light,
    Heavy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ScanKind {
    Quick,
    Full,
}

/// One check's result. Text is never built here: the UI shows `checks.<id>.<state>` from the
/// translation files with `params`, and `evidence` raw (paths, values).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct CheckResult {
    pub id: String,
    pub category: CheckCategory,
    pub cost: CheckCost,
    pub severity: Severity,
    /// Short machine word: `ok`, `missing`, `over_limit`, `timeout`, `skipped_running`…
    pub state: String,
    pub params: BTreeMap<String, String>,
    /// Raw lines that support the result (never translated).
    pub evidence: Vec<String>,
    /// Fix ids, the first one is the recommended action.
    pub fixes: Vec<String>,
    pub duration_ms: u32,
}

impl CheckResult {
    pub fn new(id: &str, category: CheckCategory, cost: CheckCost, severity: Severity, state: &str) -> Self {
        CheckResult {
            id: id.into(),
            category,
            cost,
            severity,
            state: state.into(),
            params: BTreeMap::new(),
            evidence: Vec::new(),
            fixes: Vec::new(),
            duration_ms: 0,
        }
    }
    pub fn param(mut self, k: &str, v: impl ToString) -> Self {
        self.params.insert(k.into(), v.to_string());
        self
    }
    pub fn evidence(mut self, line: impl Into<String>) -> Self {
        self.evidence.push(line.into());
        self
    }
    pub fn fix(mut self, id: &str) -> Self {
        self.fixes.push(id.into());
        self
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct SeverityCounts {
    pub ok: u32,
    pub info: u32,
    pub warning: u32,
    pub error: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ScanReport {
    pub kind: ScanKind,
    pub started_at: i64,
    pub finished_at: i64,
    /// FiveM or the game was running: checks that need it closed were skipped.
    pub game_running: bool,
    /// Sorted: errors first, then warnings, info, ok.
    pub results: Vec<CheckResult>,
    pub counts: SeverityCounts,
}

impl ScanReport {
    pub fn build(kind: ScanKind, started_at: i64, game_running: bool, mut results: Vec<CheckResult>) -> Self {
        results.sort_by(|a, b| b.severity.cmp(&a.severity).then_with(|| a.id.cmp(&b.id)));
        let mut counts = SeverityCounts::default();
        for r in &results {
            match r.severity {
                Severity::Ok => counts.ok += 1,
                Severity::Info => counts.info += 1,
                Severity::Warning => counts.warning += 1,
                Severity::Error => counts.error += 1,
            }
        }
        ScanReport { kind, started_at, finished_at: l911_core::now_ms(), game_running, results, counts }
    }
}

/// Progress of a long operation, emitted as `repair://progress`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Progress {
    /// `scan`, `fix`, `cache_clean`, `reset`.
    pub op: String,
    /// Check id, fix step…
    pub step: String,
    pub done: u32,
    pub total: u32,
}

// ---------------------------------------------------------------- fixes

/// Who carries a fix out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum FixKind {
    /// Repair changes files itself (after showing the plan).
    Run,
    /// Another section owns it: go to `route` with `?fix=<id>`.
    Route,
    /// Nothing can be changed safely from here: steps to follow, maybe a link.
    Guidance,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ChangeAction {
    Delete,
    Write,
    Restore,
    Backup,
    Keep,
    Navigate,
    Open,
}

/// One line of "what will change".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PlannedChange {
    pub action: ChangeAction,
    /// Path or label (e.g. `data\server-cache-priv`).
    pub target: String,
    pub bytes: Option<u64>,
    pub files: Option<u32>,
    /// Translation key under `plan.note.*` for an extra remark.
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct FixPlan {
    pub fix_id: String,
    pub kind: FixKind,
    /// Present for `run` fixes that can be applied now: pass it back to `fix` to confirm.
    pub token: Option<String>,
    pub changes: Vec<PlannedChange>,
    /// A backup is taken first and `undo` restores it.
    pub reversible: bool,
    pub needs_game_closed: bool,
    pub game_running: bool,
    /// `false` = nothing to do or blocked (`blocked` says why).
    pub can_apply: bool,
    /// `plan.blocked.*` key: `game_running`, `nothing_to_do`, `no_fivem`, `no_good_copy`…
    pub blocked: Option<String>,
    pub route: Option<String>,
    /// `open_link` id for guidance fixes.
    pub link: Option<String>,
    /// `guidance.<fix id>.*` keys of the steps to show (guidance fixes) or extra warnings (run fixes).
    pub notes: Vec<String>,
    pub total_bytes: u64,
    pub total_files: u32,
    /// `fix_all` only: the fix ids this combined plan covers.
    pub includes: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum OutcomeStatus {
    /// Applied completely.
    Done,
    /// Applied, but some items failed (see `errors`).
    Partial,
    /// Not owned by repair: go to `route`.
    Route,
    /// Nothing to apply: follow the steps.
    Guidance,
    /// A `run` fix called without a valid token: nothing changed, here is the plan to confirm.
    NeedsConfirm,
    /// Nothing changed.
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct FixOutcome {
    pub fix_id: String,
    pub status: OutcomeStatus,
    pub route: Option<String>,
    pub link: Option<String>,
    /// Backup taken before the change (`undo` restores it).
    pub backup_id: Option<String>,
    pub changed_files: u32,
    pub freed_bytes: u64,
    pub errors: Vec<String>,
    pub plan: Option<FixPlan>,
    pub notes: Vec<String>,
}

impl FixOutcome {
    pub fn empty(fix_id: &str, status: OutcomeStatus) -> Self {
        FixOutcome {
            fix_id: fix_id.into(),
            status,
            route: None,
            link: None,
            backup_id: None,
            changed_files: 0,
            freed_bytes: 0,
            errors: Vec::new(),
            plan: None,
            notes: Vec::new(),
        }
    }
}

// ---------------------------------------------------------------- cache

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum CacheLevel {
    Light,
    Full,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct CacheFolder {
    /// Relative to `FiveM.app\data`, e.g. `server-cache-priv`.
    pub name: String,
    /// Lowest level that cleans it; `None` = never cleaned (`game-storage`).
    pub level: Option<CacheLevel>,
    pub exists: bool,
    pub bytes: u64,
    pub files: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct CacheInfo {
    pub data_dir: String,
    pub folders: Vec<CacheFolder>,
    pub light_bytes: u64,
    /// Light + the extra full-level folders.
    pub full_bytes: u64,
    pub protected_bytes: u64,
    pub measured_at: i64,
    /// `false` = only the light folders were measured (`full_bytes` then equals `light_bytes`).
    pub full_measured: bool,
    /// READY panel (docs/requests/integration.md §5): the light cache size…
    pub size_bytes: u64,
    /// …the `RepairSettings.cache_limit_mb` limit…
    pub limit_bytes: u64,
    /// …and what the light clean (preflight slot 60) would free.
    pub cleanable_bytes: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct CleanReport {
    pub freed_bytes: u64,
    pub deleted_files: u32,
    pub kept: Vec<String>,
    /// Paths that could not be deleted (locked…).
    pub failed: Vec<String>,
}

// ---------------------------------------------------------------- status

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct LastCrash {
    pub crash_id: String,
    pub summary: String,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct RepairStatus {
    pub game_running: bool,
    pub fivem_found: bool,
    pub scanning: bool,
    pub last_quick: Option<ScanReport>,
    pub last_full: Option<ScanReport>,
    pub last_crash: Option<LastCrash>,
    /// Backup of the last full reset, if it has not been undone.
    pub reset_backup_id: Option<String>,
}
