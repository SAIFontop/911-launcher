//! Every fix id the launcher knows (repair's own + the crash KB's), what it will change (plan),
//! and how repair carries out the ones it owns (apply).
//!
//! Rules: every file change goes through `ensure_can_write` + `BackupStore` (the cache is the one
//! exception the spec makes: it is rebuilt by FiveM, so it is measured and shown, not backed up).
//! Repair needs no admin action; fixes that would (page file, drivers) are guidance only.

use crate::cache;
use crate::checks;
use crate::config::{self, CfgVerdict, SchemaKey, SettingsVerdict};
use crate::integrity::{self, BadFile};
use crate::model::{CacheLevel, ChangeAction, FixKind, FixOutcome, FixPlan, OutcomeStatus, PlannedChange, Progress};
use crate::probe::SystemProbe;
use l911_core::backup::BackupStore;
use l911_core::events::{CoreEvent, ModChangeKind};
use l911_core::{Core, ErrorPayload, FiveMPaths};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FixInfo {
    pub id: &'static str,
    pub kind: FixKind,
    pub route: Option<&'static str>,
    /// `open_link` id (guidance). `driver` is resolved per GPU vendor.
    pub link: Option<&'static str>,
    /// Number of guidance steps (`guidance.<id>.1..n`).
    pub steps: u8,
}

const fn run(id: &'static str) -> FixInfo {
    FixInfo { id, kind: FixKind::Run, route: None, link: None, steps: 0 }
}
const fn route(id: &'static str, to: &'static str) -> FixInfo {
    FixInfo { id, kind: FixKind::Route, route: Some(to), link: None, steps: 0 }
}
const fn guide(id: &'static str, link: Option<&'static str>, steps: u8) -> FixInfo {
    FixInfo { id, kind: FixKind::Guidance, route: None, link, steps }
}

/// The catalogue. Crash KB ids first (SYSTEM.md 2.5 / docs/requests/crash.md §9).
pub const CATALOGUE: &[FixInfo] = &[
    // crash KB
    guide("sys.update_gpu_driver", Some("driver"), 3),
    route("perf.lower_settings", "/performance"),
    route("perf.lower_textures", "/performance"),
    route("perf.vram_guard", "/performance"),
    run("repair.cache_clean_light"),
    run("repair.cache_clean_full"),
    guide("sys.pagefile", Some("windows.performance_options"), 3),
    route("perf.close_apps", "/performance"),
    guide("sys.disable_overlays", None, 3),
    route("mods.review", "/mods"),
    guide("sys.cpu_stability", None, 3),
    // repair checks
    run("repair.restore_fivem_files"),
    run("repair.ini_path"),
    run("repair.gta5_settings"),
    run("repair.fivem_cfg"),
    run("repair.reset_everything"),
    route("settings.paths", "/settings"),
    guide("fivem.install", Some("fivem.download"), 2),
    guide("fivem.first_start", None, 1),
    guide("gta.builds_info", None, 2),
    guide("sys.vcredist_install", Some("vcredist"), 2),
    guide("sys.dotnet10_install", Some("dotnet10"), 2),
    guide("net.check_connection", Some("cfx.status"), 3),
];

pub fn catalogue(id: &str) -> Option<&'static FixInfo> {
    CATALOGUE.iter().find(|f| f.id == id)
}

/// Fixed link targets for `open_link`. Nothing else can be opened.
pub const LINKS: &[(&str, &str)] = &[
    ("fivem.download", "https://fivem.net/"),
    ("vcredist", "https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist"),
    ("dotnet10", "https://dotnet.microsoft.com/download/dotnet/10.0"),
    ("driver.nvidia", "https://www.nvidia.com/Download/index.aspx"),
    ("driver.amd", "https://www.amd.com/en/support/download/drivers.html"),
    ("driver.intel", "https://www.intel.com/content/www/us/en/support/detect.html"),
    ("cfx.status", "https://status.cfx.re/"),
    // A Windows dialog, not a URL: System properties → Performance options (virtual memory is under "Advanced").
    ("windows.performance_options", "SystemPropertiesPerformance.exe"),
];

pub fn link_target(id: &str) -> Option<&'static str> {
    LINKS.iter().find(|(k, _)| *k == id).map(|(_, v)| *v)
}

/// Fixes that `fix_all` applies: own, reversible, and cheap. Cache cleans and the full reset are
/// never part of "repair all" (cache cannot be undone; the reset is a deliberate choice).
pub const FIX_ALL: &[&str] = &["repair.restore_fivem_files", "repair.ini_path", "repair.gta5_settings", "repair.fivem_cfg"];

pub struct FixCtx {
    pub core: Arc<Core>,
    pub probe: Arc<dyn SystemProbe>,
    pub schema: Arc<Vec<SchemaKey>>,
    pub progress: Arc<dyn Fn(Progress) + Send + Sync>,
}

fn err(code: &str, detail: impl ToString) -> ErrorPayload {
    ErrorPayload::new(code, Some(detail.to_string()))
}

fn change(action: ChangeAction, target: impl ToString) -> PlannedChange {
    PlannedChange { action, target: target.to_string(), bytes: None, files: None, note: None }
}

impl PlannedChange {
    fn bytes(mut self, b: u64) -> Self {
        self.bytes = Some(b);
        self
    }
    fn files(mut self, n: u32) -> Self {
        self.files = Some(n);
        self
    }
    fn note(mut self, key: &str) -> Self {
        self.note = Some(key.into());
        self
    }
}

fn blank_plan(info: &FixInfo, game_running: bool) -> FixPlan {
    FixPlan {
        fix_id: info.id.into(),
        kind: info.kind,
        token: None,
        changes: vec![],
        reversible: false,
        needs_game_closed: info.kind == FixKind::Run,
        game_running,
        can_apply: false,
        blocked: None,
        route: info.route.map(str::to_string),
        link: info.link.map(str::to_string),
        notes: (1..=info.steps).map(|i| format!("guidance.{}.{i}", info.id)).collect(),
        total_bytes: 0,
        total_files: 0,
        includes: vec![],
    }
}

// ---------------------------------------------------------------- backups helpers

/// Same file, whatever the separators or case (Windows paths).
pub fn same_path(a: &Path, b: &Path) -> bool {
    let n = |p: &Path| p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_ascii_lowercase();
    n(a) == n(b)
}

/// Stored copies of `path` in the backup store, newest first: `(backup id, object path)`.
pub fn stored_copies(store: &BackupStore, path: &Path) -> Vec<(String, PathBuf)> {
    let Ok(list) = store.list(Some(path)) else { return vec![] };
    list.into_iter()
        .filter_map(|s| store.get(&s.id).ok())
        .filter_map(|b| {
            let e = b.entries.iter().find(|e| same_path(&e.path, path))?;
            let obj = store.object_path(e.hash.as_ref()?);
            obj.is_file().then_some((b.id.clone(), obj))
        })
        .collect()
}

/// A stored copy of a FiveM file whose SHA-256 equals the manifest's.
fn good_copy(store: &BackupStore, bad: &BadFile) -> Option<PathBuf> {
    stored_copies(store, &bad.path).into_iter().map(|(_, o)| o).find(|o| integrity::sha256_file(o).is_ok_and(|h| h == bad.file.sha256))
}

fn restore_bytes(core: &Core, path: &Path, object: &Path) -> Result<(), ErrorPayload> {
    let bytes = fs::read(object).map_err(|e| err("repair.io", format!("{}: {e}", object.display())))?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| err("repair.io", e))?;
    }
    core.ensure_can_write()?;
    l911_core::fsutil::write_atomic(path, &bytes)?;
    Ok(())
}

// ---------------------------------------------------------------- per-fix analysis (shared by plan and apply)

struct IntegrityWork {
    restorable: Vec<(BadFile, PathBuf)>,
    lost: Vec<BadFile>,
}

fn integrity_work(core: &Core, paths: &FiveMPaths, only_citizen: bool) -> Result<IntegrityWork, ErrorPayload> {
    let manifest = integrity::load(&paths.fivem_app).map_err(|e| err("repair.no_manifest", e))?;
    let report = integrity::verify(&paths.fivem_app, &manifest, true);
    let mut w = IntegrityWork { restorable: vec![], lost: vec![] };
    for b in report.bad {
        if only_citizen && !b.file.rel.to_ascii_lowercase().starts_with("citizen\\") {
            continue;
        }
        match good_copy(&core.backups, &b) {
            Some(o) => w.restorable.push((b, o)),
            None => w.lost.push(b),
        }
    }
    Ok(w)
}

enum ConfigWork {
    Nothing,
    Clamp(Vec<config::OutOfRange>),
    RestoreFrom(String, PathBuf),
    MoveAside,
}

fn settings_work(core: &Core, path: &Path, schema: &[SchemaKey]) -> ConfigWork {
    let Ok(bytes) = fs::read(path) else { return ConfigWork::Nothing };
    match config::validate_settings(&bytes, schema) {
        SettingsVerdict::Ok => ConfigWork::Nothing,
        SettingsVerdict::OutOfRange(v) => ConfigWork::Clamp(v),
        SettingsVerdict::Malformed(_) => stored_copies(&core.backups, path)
            .into_iter()
            .find(|(_, o)| fs::read(o).is_ok_and(|b| config::validate_settings(&b, schema) == SettingsVerdict::Ok))
            .map(|(id, o)| ConfigWork::RestoreFrom(id, o))
            .unwrap_or(ConfigWork::MoveAside),
    }
}

fn cfg_work(core: &Core, path: &Path) -> ConfigWork {
    let Ok(bytes) = fs::read(path) else { return ConfigWork::Nothing };
    match config::validate_cfg(&bytes) {
        CfgVerdict::Ok { .. } | CfgVerdict::Empty => ConfigWork::Nothing,
        CfgVerdict::Broken(_) => stored_copies(&core.backups, path)
            .into_iter()
            .find(|(_, o)| fs::read(o).is_ok_and(|b| matches!(config::validate_cfg(&b), CfgVerdict::Ok { .. })))
            .map(|(id, o)| ConfigWork::RestoreFrom(id, o))
            .unwrap_or(ConfigWork::MoveAside),
    }
}

pub fn gta_candidates(ctx: &FixCtx, paths: &FiveMPaths) -> Vec<PathBuf> {
    let current = checks::read_iv_path(&paths.citizenfx_ini).flatten().map(PathBuf::from);
    let mut v: Vec<PathBuf> = Vec::new();
    let mut push = |p: &Path| {
        let same = current.as_deref().is_some_and(|c| c.as_os_str().eq_ignore_ascii_case(p.as_os_str()));
        if !same && l911_core::paths::is_valid_gta_dir(p) && !v.iter().any(|x| x.as_os_str().eq_ignore_ascii_case(p.as_os_str())) {
            v.push(p.to_path_buf());
        }
    };
    for g in [&paths.gta_path, &paths.gta_path_cl2].into_iter().flatten() {
        push(g);
    }
    for g in ctx.probe.gta_install_candidates() {
        push(&g);
    }
    v
}

/// Top-level entries of FiveM.app the reset backs up: everything except `data`, `logs`, `crashes`
/// (caches and FiveM's own history; the reset does not change them), plus `mods`/`plugins` even if absent.
pub fn reset_roots(paths: &FiveMPaths) -> Vec<PathBuf> {
    let skip = ["data", "logs", "crashes"];
    let mut roots: Vec<PathBuf> = fs::read_dir(&paths.fivem_app)
        .map(|rd| rd.flatten().filter(|e| !skip.iter().any(|s| e.file_name().to_string_lossy().eq_ignore_ascii_case(s))).map(|e| e.path()).collect())
        .unwrap_or_default();
    for extra in [paths.mods_dir(), paths.plugins_dir()] {
        if !roots.iter().any(|r| r == &extra) {
            roots.push(extra);
        }
    }
    roots.push(paths.citizenfx_dir.clone());
    roots.sort();
    roots
}

fn dir_contents(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.path()).collect()).unwrap_or_default()
}

// ---------------------------------------------------------------- plan

/// What `fix_id` would change right now. Read-only.
pub fn plan(ctx: &FixCtx, fix_id: &str) -> Result<FixPlan, ErrorPayload> {
    let info = catalogue(fix_id).ok_or_else(|| err("repair.unknown_fix", fix_id))?;
    let running = ctx.core.is_running();
    let mut p = blank_plan(info, running);
    if info.kind == FixKind::Guidance {
        if info.link == Some("driver") {
            let gpus = ctx.probe.gpu_drivers();
            let vendor = gpus.iter().find(|g| g.is_discrete()).or(gpus.first()).map(|g| g.vendor()).unwrap_or("other");
            p.link = match vendor {
                "nvidia" | "amd" | "intel" => Some(format!("driver.{vendor}")),
                _ => None,
            };
        }
        if let Some(l) = &p.link {
            p.changes.push(change(ChangeAction::Open, l));
        }
        return Ok(p);
    }
    if info.kind == FixKind::Route {
        p.changes.push(change(ChangeAction::Navigate, info.route.unwrap_or_default()));
        return Ok(p);
    }
    let paths = match ctx.core.require_paths() {
        Ok(x) => x,
        Err(_) => {
            p.blocked = Some("no_fivem".into());
            return Ok(p);
        }
    };
    match fix_id {
        "repair.cache_clean_light" | "repair.cache_clean_full" => {
            let level = if fix_id.ends_with("light") { CacheLevel::Light } else { CacheLevel::Full };
            let info = cache::info(&paths.data_dir(), level == CacheLevel::Light);
            for f in info.folders.iter().filter(|f| f.exists) {
                match f.level {
                    Some(l) if cache::included(Some(l), level) => {
                        let note = if f.name.starts_with("nui-storage") { "nui_local_storage" } else { "rebuilds" };
                        p.changes.push(change(ChangeAction::Delete, format!("data\\{}", f.name)).bytes(f.bytes).files(f.files).note(note));
                        p.total_bytes += f.bytes;
                        p.total_files += f.files;
                    }
                    None => p.changes.push(change(ChangeAction::Keep, format!("data\\{}", f.name)).note("never_touched")),
                    _ => {}
                }
            }
            if paths.data_dir().join("cache").join(cache::KEEP_IN_CACHE[0]).exists() {
                p.changes.push(change(ChangeAction::Keep, format!("data\\cache\\{}", cache::KEEP_IN_CACHE[0])).note("marker"));
            }
            p.notes.push("plan.note.cache_not_backed_up".into());
            if p.total_files == 0 {
                p.blocked = Some("nothing_to_do".into());
            }
        }
        "repair.restore_fivem_files" => {
            let w = integrity_work(&ctx.core, &paths, false)?;
            if !w.restorable.is_empty() {
                p.changes.push(change(ChangeAction::Backup, "FiveM.app").files(w.restorable.len() as u32));
            }
            for (b, _) in &w.restorable {
                p.changes.push(change(ChangeAction::Restore, &b.file.rel).bytes(b.file.size));
                p.total_bytes += b.file.size;
                p.total_files += 1;
            }
            for b in &w.lost {
                p.changes.push(change(ChangeAction::Keep, &b.file.rel).note("no_good_copy"));
            }
            p.reversible = true;
            if !w.lost.is_empty() {
                p.notes.push("plan.note.fivem_updater".into());
            }
            if w.restorable.is_empty() {
                p.blocked = Some(if w.lost.is_empty() { "nothing_to_do" } else { "no_good_copy" }.into());
            }
        }
        "repair.ini_path" => {
            p.reversible = true;
            match gta_candidates(ctx, &paths).first() {
                Some(c) => {
                    p.changes.push(change(ChangeAction::Backup, paths.citizenfx_ini.display()).files(1));
                    p.changes.push(change(ChangeAction::Write, format!("IVPath={}", c.display())));
                    p.total_files = 1;
                }
                None => {
                    p.blocked = Some("no_candidate".into());
                    p.route = Some("/settings".into());
                }
            }
        }
        "repair.gta5_settings" | "repair.fivem_cfg" => {
            let path = paths.citizenfx_dir.join(if fix_id == "repair.gta5_settings" { "gta5_settings.xml" } else { "fivem.cfg" });
            let work = if fix_id == "repair.gta5_settings" { settings_work(&ctx.core, &path, &ctx.schema) } else { cfg_work(&ctx.core, &path) };
            p.reversible = true;
            match work {
                ConfigWork::Nothing => p.blocked = Some("nothing_to_do".into()),
                ConfigWork::Clamp(v) => {
                    p.changes.push(change(ChangeAction::Backup, path.display()).files(1));
                    for x in v {
                        p.changes.push(change(ChangeAction::Write, format!("{}: {} → {}", x.path, x.value, x.fixed)));
                    }
                    p.total_files = 1;
                }
                ConfigWork::RestoreFrom(id, _) => {
                    p.changes.push(change(ChangeAction::Backup, path.display()).files(1));
                    p.changes.push(change(ChangeAction::Restore, format!("{} ← {id}", path.display())).note("last_good_copy"));
                    p.total_files = 1;
                }
                ConfigWork::MoveAside => {
                    p.changes.push(change(ChangeAction::Backup, path.display()).files(1));
                    let note = if fix_id == "repair.gta5_settings" { "game_recreates" } else { "fivem_recreates" };
                    p.changes.push(change(ChangeAction::Delete, path.display()).note(note));
                    p.total_files = 1;
                }
            }
        }
        "repair.reset_everything" => {
            let roots = reset_roots(&paths);
            let (mut bytes, mut files) = (0u64, 0u32);
            for r in &roots {
                if r.is_dir() {
                    let (b, f) = cache::measure(r);
                    bytes += b;
                    files += f;
                } else if let Ok(m) = fs::metadata(r) {
                    bytes += m.len();
                    files += 1;
                }
            }
            p.changes.push(change(ChangeAction::Backup, "FiveM.app (without data, logs, crashes) + CitizenFX").bytes(bytes).files(files).note("pinned"));
            for d in [paths.mods_dir(), paths.plugins_dir()] {
                let (b, f) = cache::measure(&d);
                if f > 0 {
                    p.changes.push(change(ChangeAction::Delete, d.strip_prefix(&paths.fivem_app).unwrap_or(&d).display()).bytes(b).files(f).note("mods_removed"));
                }
            }
            if let Ok(manifest) = integrity::load(&paths.fivem_app) {
                let extras = integrity::citizen_extras(&paths.fivem_app, &manifest);
                for e in &extras {
                    p.changes.push(change(ChangeAction::Delete, e.strip_prefix(&paths.fivem_app).unwrap_or(e).display()).note("not_shipped"));
                }
                let w = integrity_work(&ctx.core, &paths, true)?;
                for (b, _) in &w.restorable {
                    p.changes.push(change(ChangeAction::Restore, &b.file.rel));
                }
                for b in &w.lost {
                    p.changes.push(change(ChangeAction::Keep, &b.file.rel).note("no_good_copy"));
                }
            } else {
                p.notes.push("plan.note.no_manifest".into());
            }
            let c = cache::info(&paths.data_dir(), false);
            p.changes.push(change(ChangeAction::Delete, "data (cache, full)").bytes(c.full_bytes).note("rebuilds"));
            p.changes.push(change(ChangeAction::Keep, "data\\game-storage").note("never_touched"));
            p.total_bytes = bytes;
            p.total_files = files;
            p.reversible = true;
            p.notes.push("plan.note.reset_undo".into());
            p.notes.push("plan.note.cache_not_backed_up".into());
        }
        _ => return Err(err("repair.unknown_fix", fix_id)),
    }
    if running && p.blocked.is_none() {
        p.blocked = Some("game_running".into());
    }
    p.can_apply = p.blocked.is_none();
    Ok(p)
}

// ---------------------------------------------------------------- apply

fn done(fix_id: &str) -> FixOutcome {
    FixOutcome::empty(fix_id, OutcomeStatus::Done)
}

fn progress(ctx: &FixCtx, op: &str, step: &str, done: u32, total: u32) {
    (ctx.progress)(Progress { op: op.into(), step: step.into(), done, total });
}

/// Applies a `run` fix. The caller has checked the confirmation token.
pub fn apply(ctx: &FixCtx, fix_id: &str) -> Result<FixOutcome, ErrorPayload> {
    let info = catalogue(fix_id).ok_or_else(|| err("repair.unknown_fix", fix_id))?;
    if info.kind != FixKind::Run {
        return Err(err("repair.not_runnable", fix_id));
    }
    let core = &ctx.core;
    core.ensure_can_write()?;
    let paths = core.require_paths()?;
    let outcome = match fix_id {
        "repair.cache_clean_light" | "repair.cache_clean_full" => {
            let level = if fix_id.ends_with("light") { CacheLevel::Light } else { CacheLevel::Full };
            progress(ctx, "cache_clean", "delete", 0, 1);
            core.ensure_can_write()?;
            let r = cache::clean(&paths.data_dir(), level);
            progress(ctx, "cache_clean", "delete", 1, 1);
            FixOutcome {
                status: if r.failed.is_empty() { OutcomeStatus::Done } else { OutcomeStatus::Partial },
                freed_bytes: r.freed_bytes,
                changed_files: r.deleted_files,
                errors: r.failed.into_iter().take(50).collect(),
                ..done(fix_id)
            }
        }
        "repair.restore_fivem_files" => {
            let w = integrity_work(core, &paths, false)?;
            if w.restorable.is_empty() {
                return Err(err("repair.nothing_to_do", fix_id));
            }
            let targets: Vec<PathBuf> = w.restorable.iter().map(|(b, _)| b.path.clone()).collect();
            let backup = core.backups.capture(&targets, "repair: restore FiveM files", "repair")?;
            let mut out = FixOutcome { backup_id: Some(backup.id), ..done(fix_id) };
            let total = w.restorable.len() as u32;
            for (i, (b, obj)) in w.restorable.iter().enumerate() {
                progress(ctx, "fix", &b.file.rel, i as u32, total);
                match restore_bytes(core, &b.path, obj).and_then(|_| {
                    integrity::sha256_file(&b.path).ok().filter(|h| *h == b.file.sha256).map(|_| ()).ok_or_else(|| err("repair.verify", &b.file.rel))
                }) {
                    Ok(()) => out.changed_files += 1,
                    Err(e) => out.errors.push(format!("{}: {}", b.file.rel, e.detail.unwrap_or(e.code))),
                }
            }
            for b in &w.lost {
                out.errors.push(format!("{}: no good copy", b.file.rel));
            }
            if !out.errors.is_empty() {
                out.status = OutcomeStatus::Partial;
            }
            out
        }
        "repair.ini_path" => {
            let cand = gta_candidates(ctx, &paths).into_iter().next().ok_or_else(|| err("repair.no_candidate", "no valid GTA folder found"))?;
            let ini = &paths.citizenfx_ini;
            let text = fs::read_to_string(ini).unwrap_or_default();
            let backup = core.backups.capture(std::slice::from_ref(ini), "repair: CitizenFX.ini IVPath", "repair")?;
            core.ensure_can_write()?;
            l911_core::fsutil::write_atomic(ini, config::set_iv_path(&text, &cand.display().to_string()).as_bytes())?;
            core.rediscover_paths().ok();
            FixOutcome { backup_id: Some(backup.id), changed_files: 1, ..done(fix_id) }
        }
        "repair.gta5_settings" | "repair.fivem_cfg" => {
            let path = paths.citizenfx_dir.join(if fix_id == "repair.gta5_settings" { "gta5_settings.xml" } else { "fivem.cfg" });
            let work = if fix_id == "repair.gta5_settings" { settings_work(core, &path, &ctx.schema) } else { cfg_work(core, &path) };
            if matches!(work, ConfigWork::Nothing) {
                return Err(err("repair.nothing_to_do", fix_id));
            }
            let backup = core.backups.capture(std::slice::from_ref(&path), &format!("repair: {fix_id}"), "repair")?;
            core.ensure_can_write()?;
            match work {
                ConfigWork::Clamp(v) => {
                    let text = fs::read_to_string(&path).map_err(|e| err("repair.io", e))?;
                    l911_core::fsutil::write_atomic(&path, config::clamp_settings(&text, &v).as_bytes())?;
                }
                ConfigWork::RestoreFrom(_, obj) => restore_bytes(core, &path, &obj)?,
                ConfigWork::MoveAside => fs::remove_file(&path).map_err(|e| err("repair.io", e))?,
                ConfigWork::Nothing => {}
            }
            FixOutcome { backup_id: Some(backup.id), changed_files: 1, ..done(fix_id) }
        }
        "repair.reset_everything" => reset(ctx, &paths)?,
        _ => return Err(err("repair.unknown_fix", fix_id)),
    };
    core.events.publish(CoreEvent::RepairCompleted {
        fix_id: fix_id.into(),
        ok: outcome.status == OutcomeStatus::Done,
        detail: (!outcome.errors.is_empty()).then(|| outcome.errors.join("; ")),
    });
    Ok(outcome)
}

/// Owner tag that keeps reset backups out of `gc`.
pub const RESET_PIN: &str = "repair:reset";

/// SYSTEM.md 2.4 "إعادة الضبط الكاملة".
fn reset(ctx: &FixCtx, paths: &FiveMPaths) -> Result<FixOutcome, ErrorPayload> {
    let core = &ctx.core;
    let total = 4;
    // 1. Full backup (pinned so gc keeps it).
    progress(ctx, "reset", "backup", 0, total);
    let roots = reset_roots(paths);
    let backup = core.backups.capture(&roots, "repair: full reset", "repair")?;
    core.backups.pin(&backup.id, RESET_PIN)?;
    let mut out = FixOutcome { backup_id: Some(backup.id.clone()), ..done("repair.reset_everything") };

    // 2. Remove every mod (the mods section re-syncs on `ModChanged { mod_id: "*" }`).
    progress(ctx, "reset", "mods", 1, total);
    for dir in [paths.mods_dir(), paths.plugins_dir()] {
        for entry in dir_contents(&dir) {
            core.ensure_can_write()?;
            let r = if entry.is_dir() { fs::remove_dir_all(&entry) } else { fs::remove_file(&entry) };
            match r {
                Ok(()) => out.changed_files += 1,
                Err(e) => out.errors.push(format!("{}: {e}", entry.display())),
            }
        }
    }

    // 3. citizen\ back to what FiveM shipped (content_index.xml): drop extras, restore changed files.
    progress(ctx, "reset", "citizen", 2, total);
    match integrity::load(&paths.fivem_app) {
        Ok(manifest) => {
            for extra in integrity::citizen_extras(&paths.fivem_app, &manifest) {
                core.ensure_can_write()?;
                match fs::remove_file(&extra) {
                    Ok(()) => out.changed_files += 1,
                    Err(e) => out.errors.push(format!("{}: {e}", extra.display())),
                }
            }
            let w = integrity_work(core, paths, true)?;
            for (b, obj) in &w.restorable {
                match restore_bytes(core, &b.path, obj) {
                    Ok(()) => out.changed_files += 1,
                    Err(e) => out.errors.push(format!("{}: {}", b.file.rel, e.detail.unwrap_or(e.code))),
                }
            }
            for b in &w.lost {
                out.errors.push(format!("{}: no good copy (FiveM's updater replaces it)", b.file.rel));
            }
        }
        Err(e) => out.errors.push(e),
    }

    // 4. Full cache clean (game-storage untouched).
    progress(ctx, "reset", "cache", 3, total);
    core.ensure_can_write()?;
    let c = cache::clean(&paths.data_dir(), CacheLevel::Full);
    out.freed_bytes = c.freed_bytes;
    out.changed_files += c.deleted_files;
    out.errors.extend(c.failed.into_iter().map(|f| format!("{f}: locked")));
    progress(ctx, "reset", "done", total, total);

    core.events.publish(CoreEvent::ModChanged { mod_id: "*".into(), kind: ModChangeKind::Uninstalled, backup_id: Some(backup.id) });
    if !out.errors.is_empty() {
        out.status = OutcomeStatus::Partial;
    }
    Ok(out)
}

/// Every fix id the crash KB can return must be known here (tested against rules/crash_kb.json).
pub const CRASH_KB_FIX_IDS: &[&str] = &[
    "sys.update_gpu_driver",
    "perf.lower_settings",
    "perf.lower_textures",
    "perf.vram_guard",
    "repair.cache_clean_light",
    "repair.cache_clean_full",
    "sys.pagefile",
    "perf.close_apps",
    "sys.disable_overlays",
    "mods.review",
    "sys.cpu_stability",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_ids_unique_and_links_resolve() {
        let mut ids: Vec<&str> = CATALOGUE.iter().map(|f| f.id).collect();
        ids.sort();
        let n = ids.len();
        ids.dedup();
        assert_eq!(n, ids.len());
        for f in CATALOGUE {
            if let Some(l) = f.link {
                assert!(l == "driver" || link_target(l).is_some(), "{}: link {l}", f.id);
            }
            if f.kind == FixKind::Route {
                assert!(f.route.is_some_and(|r| r.starts_with('/')));
            }
            if f.kind == FixKind::Guidance {
                assert!(f.steps > 0, "{}: guidance needs steps", f.id);
            }
        }
        for l in LINKS {
            assert!(l.1.starts_with("https://") || l.1.ends_with(".exe"));
        }
    }

    #[test]
    fn every_crash_kb_fix_id_is_covered() {
        let kb: serde_json::Value = serde_json::from_str(include_str!("../../../rules/crash_kb.json")).unwrap();
        let mut ids: Vec<String> = kb["entries"].as_array().unwrap().iter().flat_map(|e| e["fix_ids"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string())).collect();
        ids.sort();
        ids.dedup();
        for id in &ids {
            assert!(catalogue(id).is_some(), "crash KB fix {id} has no entry");
            assert!(CRASH_KB_FIX_IDS.contains(&id.as_str()), "{id} listed");
        }
        for id in CRASH_KB_FIX_IDS {
            assert!(catalogue(id).is_some());
        }
        // Route targets match where the crash UI navigates (crashes/model.ts fixRoute).
        for f in CATALOGUE {
            let expected = match f.id.split('.').next().unwrap() {
                "perf" => Some("/performance"),
                "mods" => Some("/mods"),
                _ => None,
            };
            if let Some(e) = expected {
                assert_eq!(f.route, Some(e), "{}", f.id);
            }
        }
    }
}
