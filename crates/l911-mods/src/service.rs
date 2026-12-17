//! `ModsService`: SYSTEM.md 2.3 end to end. Commands in `lib.rs` are thin wrappers.

use crate::archive::Archives;
use crate::db::{Db, FileRow, ModRow};
use crate::detect::{Analysis, AssetIndex, Ctx, Pending};
use crate::engine::{blob_path, get_value, val_fmt, Engine, Fault, Guard};
use crate::error::{ModsError, Result};
use crate::layout::{join_rel, Layout, Target};
use crate::model::*;
use crate::rules::{self, PureRules};
use crate::staging::{self, Limits};
use l911_core::events::{CoreEvent, ModChangeKind, NotifyLevel};
use l911_core::{now_ms, Core};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const EV_PROGRESS: &str = "mods://progress";
pub const EV_CHANGED: &str = "mods://changed";
pub const EV_ACTIVE: &str = "mods://active-set";

pub const EDIT_GRAPHICS: &str = "edit-graphics";
pub const EDIT_WEAPONS: &str = "edit-weapons";
pub const PROFILE_OVERRIDES: &str = "profile-overrides";
const PRESET_PREFIX: &str = "preset-";

pub const VS_FILE: &str = "app/citizen/common/data/visualsettings.dat";
pub const WEATHER_FILE: &str = "app/citizen/common/data/levels/gta5/weather.xml";
pub const WEAPONS_FILE: &str = "app/citizen/common/data/ai/weapons.meta";
pub const SETTINGS_FILE: &str = "cfx/gta5_settings.xml";

pub type Emit = Box<dyn Fn(&str, serde_json::Value) + Send + Sync>;

struct Staged {
    dir: PathBuf,
    info: StagingInfo,
}

pub struct ModsService {
    pub core: Arc<Core>,
    pub db: Mutex<Db>,
    pub archives: Arc<dyn Archives>,
    pub rules: PureRules,
    pub data: PathBuf,
    pub fault: Fault,
    op: tokio::sync::Mutex<()>,
    staged: Mutex<HashMap<String, Staged>>,
    index: tokio::sync::Mutex<Option<AssetIndex>>,
    temp_disabled: Mutex<HashSet<ModId>>,
    emit: Emit,
}

fn ins<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// `visualsettings` / `weather` / `timecycle:w_clear` → scoped file.
pub fn graphics_file(id: &str) -> Result<String> {
    Ok(match id {
        "visualsettings" => VS_FILE.into(),
        "weather" => WEATHER_FILE.into(),
        _ => match id.strip_prefix("timecycle:") {
            Some(w) if !w.is_empty() && w.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') => format!("app/citizen/common/data/timecycle/{}.xml", w.to_ascii_lowercase()),
            _ => return Err(ModsError::Invalid(format!("unknown graphics file {id}"))),
        },
    })
}

fn fmt_num(v: f64) -> String {
    let s = format!("{v:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s.is_empty() || s == "-0" {
        "0".into()
    } else {
        s
    }
}

/// `mul`: every number of the value × f, keeping each number's decimals (`1.0000` → `1.5000`).
fn mul_value(base: &str, f: f64) -> String {
    base.split_whitespace()
        .map(|t| match t.parse::<f64>() {
            Ok(x) => match t.split_once('.') {
                Some((_, d)) if !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()) => format!("{:.*}", d.len(), x * f),
                _ => fmt_num(x * f),
            },
            Err(_) => t.to_string(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

impl ModsService {
    pub fn new(core: Arc<Core>, archives: Arc<dyn Archives>, emit: Emit) -> Result<Arc<ModsService>> {
        let data = core.dirs.root.join("mods");
        std::fs::create_dir_all(&data).map_err(ModsError::io(&data))?;
        let db = Db::open(&core.dirs.db_file("mods"))?;
        let rules = PureRules::load(Some(&core.dirs.root.join("rules")));
        core.settings.register::<ModsSettings>();
        let svc = Arc::new(ModsService {
            core,
            db: Mutex::new(db),
            archives,
            rules,
            data,
            fault: Fault::default(),
            op: tokio::sync::Mutex::new(()),
            staged: Mutex::new(HashMap::new()),
            index: tokio::sync::Mutex::new(None),
            temp_disabled: Mutex::new(HashSet::new()),
            emit,
        });
        // Leftover staging folders from a previous run.
        let _ = std::fs::remove_dir_all(svc.data.join("staging"));
        let _ = std::fs::remove_dir_all(svc.data.join("work"));
        Ok(svc)
    }

    pub fn layout(&self) -> Result<Layout> {
        let p = self.core.require_paths()?;
        Ok(Layout::from_paths(&p, self.data.clone()))
    }

    fn engine<'a>(&'a self, layout: &'a Layout) -> Engine<'a> {
        Engine { core: &self.core, layout, archives: self.archives.as_ref(), db: &self.db, fault: &self.fault }
    }

    fn settings(&self) -> ModsSettings {
        self.core.settings.load::<ModsSettings>().unwrap_or_default()
    }

    fn progress(&self, op_id: &str, mod_id: Option<&str>, step: u8, state: StepState, detail: Option<String>) {
        let p = Progress { op_id: op_id.into(), mod_id: mod_id.map(str::to_string), step, state, detail };
        (self.emit)(EV_PROGRESS, serde_json::to_value(p).unwrap_or_default());
    }

    fn changed(&self, mod_id: &str, kind: ModChangeKind, backup_id: Option<String>) {
        self.core.events.publish(CoreEvent::ModChanged { mod_id: mod_id.into(), kind, backup_id });
        (self.emit)(EV_CHANGED, serde_json::json!({ "mod_id": mod_id }));
        self.emit_active();
    }

    pub fn emit_active(&self) {
        if let Ok(a) = self.active() {
            (self.emit)(EV_ACTIVE, serde_json::to_value(a).unwrap_or_default());
        }
    }

    // ================================================================ status / list

    pub async fn status(&self) -> ModsStatus {
        let paths = self.core.paths().ok();
        let sidecar = self.archives.available().await;
        let db = ins(&self.db);
        let mods = db.mods().unwrap_or_default();
        let conflicts = conflicts_of(&db).map(|c| c.iter().filter(|c| !c.same).count() as u32).unwrap_or(0);
        drop(db);
        ModsStatus {
            fivem_found: paths.is_some(),
            gta_found: paths.as_ref().is_some_and(|p| p.gta_path_valid),
            sidecar,
            game_running: self.core.is_running(),
            mods_dir: paths.as_ref().map(|p| p.fivem_app.join("mods").display().to_string()),
            installed: mods.iter().filter(|m| !is_internal(&m.id)).count() as u32,
            enabled: mods.iter().filter(|m| m.enabled && !is_internal(&m.id)).count() as u32,
            conflicts,
            active_profile: self.settings().active_profile,
            client_pure_level: paths.and_then(|p| p.pure_level),
        }
    }

    pub fn list(&self) -> Result<Vec<ModInfo>> {
        let db = ins(&self.db);
        let temp = ins(&self.temp_disabled).clone();
        let all = db.all_files()?;
        let mut count: HashMap<String, u32> = HashMap::new();
        let mut by_target: HashMap<&str, Vec<&FileRow>> = HashMap::new();
        for f in &all {
            *count.entry(f.mod_id.clone()).or_default() += 1;
            by_target.entry(f.target.as_str()).or_default().push(f);
        }
        let mut conflicts: HashMap<String, u32> = HashMap::new();
        for rows in by_target.values().filter(|r| r.len() > 1) {
            for r in rows {
                *conflicts.entry(r.mod_id.clone()).or_default() += 1;
            }
        }
        Ok(db
            .mods()?
            .into_iter()
            .map(|m| ModInfo {
                targets: count.get(&m.id).copied().unwrap_or(0),
                conflicts: conflicts.get(&m.id).copied().unwrap_or(0),
                temp_disabled: temp.contains(&m.id),
                compat: self.rules.compat(m.category),
                id: m.id,
                name: m.name,
                version: m.version,
                author: m.author,
                kind: m.kind,
                category: m.category,
                source_hash: m.source_hash,
                installed_at: m.installed_at,
                enabled: m.enabled,
                load_order: m.load_order,
                backup_id: m.backup_id,
                warnings: m.warnings,
                preview: m.preview,
            })
            .collect())
    }

    pub fn files(&self, mod_id: &str) -> Result<Vec<ModFileRow>> {
        let layout = self.layout().ok();
        let rows = ins(&self.db).files_of(mod_id)?;
        Ok(rows
            .into_iter()
            .map(|r| ModFileRow {
                display: layout.as_ref().map(|l| l.display(&r.target)).unwrap_or_else(|| r.target.clone()),
                target: r.target,
                target_kind: r.kind,
                hash: r.hash,
                op: r.op,
            })
            .collect())
    }

    /// The mods FiveM loads now (enabled, minus the ones PLAY disabled for this session).
    pub fn active(&self) -> Result<ActiveSet> {
        let temp = ins(&self.temp_disabled).clone();
        let mut mod_ids: Vec<String> = ins(&self.db).mods()?.into_iter().filter(|m| m.enabled && !temp.contains(&m.id)).map(|m| m.id).collect();
        mod_ids.sort();
        Ok(ActiveSet { mod_ids, at: now_ms() })
    }

    // ================================================================ import / plan / install

    async fn asset_index(&self, layout: &Layout) -> Option<AssetIndex> {
        let mut g = self.index.lock().await;
        if g.is_none() {
            let gta = layout.gta.as_ref()?;
            if !self.archives.available().await {
                return None;
            }
            match AssetIndex::build(gta, self.archives.as_ref(), &layout.cache()).await {
                Ok(ix) => *g = Some(ix),
                Err(e) => tracing::warn!(%e, "asset index unavailable"),
            }
        }
        g.clone()
    }

    /// Steps 1–2 (+ the security scan of step 3).
    pub async fn import(&self, src: &Path) -> Result<StagingInfo> {
        let layout = self.layout()?;
        let id = format!("s{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
        let dir = layout.staging().join(&id);
        self.progress(&id, None, 1, StepState::Running, src.file_name().map(|n| n.to_string_lossy().to_string()));
        let limits = Limits::with_gb(self.settings().max_unpacked_gb);
        let src2 = src.to_path_buf();
        let dir2 = dir.clone();
        let imported = tokio::task::spawn_blocking(move || staging::import(&src2, &dir2, limits)).await.map_err(|e| ModsError::Invalid(e.to_string()))?;
        let imported = match imported {
            Ok(i) => i,
            Err(e) => {
                self.progress(&id, None, 1, StepState::Failed, Some(e.to_string()));
                return Err(e);
            }
        };
        self.progress(&id, None, 1, StepState::Ok, Some(format!("{} files", imported.files.len())));
        let mut warnings = imported.warnings;
        match staging::scan(&imported.files) {
            Ok(w) => warnings.extend(w),
            Err(e) => {
                self.progress(&id, None, 3, StepState::Failed, Some(e.to_string()));
                let _ = std::fs::remove_dir_all(&dir);
                return Err(e);
            }
        }
        self.progress(&id, None, 2, StepState::Running, None);
        let a = self.analyze(&layout, &dir, &imported.files, &[]).await;
        let a = match a {
            Ok(a) => a,
            Err(e) => {
                self.progress(&id, None, 2, StepState::Failed, Some(e.to_string()));
                let _ = std::fs::remove_dir_all(&dir);
                return Err(e);
            }
        };
        self.progress(&id, None, 2, StepState::Ok, None);
        let stem = src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "mod".into());
        let kind = a.detections.first().map(|d| d.kind).unwrap_or(ModKind::LooseAsset);
        let info = StagingInfo {
            staging_id: id.clone(),
            source_name: src.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
            source_hash: imported.source_hash,
            total_size: imported.files.iter().map(|f| f.size).sum(),
            files: imported.files,
            detections: a.detections.clone(),
            kind,
            name: a.name.clone().unwrap_or(stem),
            version: a.version.clone(),
            author: a.author.clone(),
            warnings,
        };
        ins(&self.staged).insert(id, Staged { dir, info: info.clone() });
        Ok(info)
    }

    async fn analyze(&self, layout: &Layout, dir: &Path, files: &[StagedFile], targets: &[TargetChoice]) -> Result<Analysis> {
        let needs_index = files.iter().any(|f| {
            let e = staging::ext_of(&f.path);
            crate::detect::ASSET_EXT.contains(&e.as_str()) || e == "xml"
        });
        let index = if needs_index { self.asset_index(layout).await } else { None };
        let engine = self.engine(layout);
        let ctx = Ctx { layout, archives: self.archives.as_ref(), rules: &self.rules, engine: &engine, index: index.as_ref() };
        ctx.analyze(dir, files, targets).await
    }

    fn staged_info(&self, id: &str) -> Result<(PathBuf, StagingInfo)> {
        let g = ins(&self.staged);
        let s = g.get(id).ok_or_else(|| ModsError::NotFound(format!("staging {id}")))?;
        Ok((s.dir.clone(), s.info.clone()))
    }

    /// Steps 3–4: what would happen (step 5 shows it).
    pub async fn plan(&self, staging_id: &str, opts: &InstallOptions) -> Result<Plan> {
        let layout = self.layout()?;
        let (dir, info) = self.staged_info(staging_id)?;
        self.progress(staging_id, None, 3, StepState::Running, None);
        let a = self.analyze(&layout, &dir, &info.files, &opts.targets).await?;
        let plan = self.make_plan(&layout, &info, &a)?;
        self.progress(staging_id, None, 4, StepState::Ok, Some(format!("{} ops", plan.ops.len())));
        Ok(plan)
    }

    fn make_plan(&self, layout: &Layout, info: &StagingInfo, a: &Analysis) -> Result<Plan> {
        let db = ins(&self.db);
        let mut ops = Vec::new();
        let (mut new_files, mut replaced, mut merged, mut deleted) = (0, 0, 0, 0);
        let mut archives = BTreeSet::new();
        let mut category = Category::Audio;
        for p in &a.pending {
            let conflicts_with: Vec<String> = db.files_for(&p.target)?.into_iter().map(|r| r.mod_id).filter(|m| !is_internal(m)).collect();
            if p.kind == TargetKind::RpfEntry {
                let t = Target::parse(&p.target)?;
                if !join_rel(&layout.app, &t.file)?.is_file() {
                    archives.insert(t.file.clone());
                }
            }
            match p.change {
                ChangeKind::New => new_files += 1,
                ChangeKind::Replace => replaced += 1,
                ChangeKind::Merge => merged += 1,
                ChangeKind::Delete => deleted += 1,
            }
            category = category.max(p.category);
            ops.push(PlanOp { display: layout.display(&p.target), target: p.target.clone(), target_kind: p.kind, source: p.source.clone(), change: p.change, category: p.category, conflicts_with });
        }
        let mut warnings = info.warnings.clone();
        for w in &a.warnings {
            if !warnings.contains(w) {
                warnings.push(w.clone());
            }
        }
        // A whole-archive file target colliding with managed entries of the same archive (or the reverse).
        for p in &a.pending {
            let clash = match p.kind {
                TargetKind::File if p.target.ends_with(".rpf") => !db.targets_like(&format!("rpf:{}|", p.target.trim_start_matches("file:app/")))?.is_empty(),
                TargetKind::RpfEntry => {
                    let t = Target::parse(&p.target)?;
                    !db.files_for(&Target::file(&format!("app/{}", t.file)))?.is_empty()
                }
                _ => false,
            };
            if clash {
                warnings.push(Warning::new("whole_archive_conflict", Severity::Danger, Some(&layout.display(&p.target)), None));
            }
        }
        if ops.is_empty() && a.needs_target.is_empty() {
            warnings.push(Warning::new("nothing_to_install", Severity::Warn, None, None));
        }
        let blocked = warnings.iter().any(|w| w.code == "whole_archive_conflict") || (ops.is_empty() && a.needs_target.is_empty());
        Ok(Plan {
            staging_id: info.staging_id.clone(),
            name: info.name.clone(),
            version: info.version.clone(),
            kind: info.kind,
            category,
            ops,
            warnings,
            needs_target: a.needs_target.clone(),
            needs_consent: a.needs_consent,
            archives_to_copy: archives.into_iter().collect(),
            compat: self.rules.compat(category),
            new_files,
            replaced,
            merged,
            deleted,
            blocked,
        })
    }

    /// Steps 6 (the call itself is the approval) → 10.
    pub async fn install(&self, staging_id: &str, opts: InstallOptions) -> Result<ModInfo> {
        let _op = self.op.lock().await;
        let layout = self.layout()?;
        let (dir, info) = self.staged_info(staging_id)?;
        let a = self.analyze(&layout, &dir, &info.files, &opts.targets).await?;
        let plan = self.make_plan(&layout, &info, &a)?;
        if !plan.needs_target.is_empty() {
            return Err(ModsError::Invalid(format!("needs_target: {}", plan.needs_target.join(", "))));
        }
        if plan.needs_consent && !opts.accept_plugins {
            return Err(ModsError::NeedsConsent("plugins (.asi/.dll)".into()));
        }
        if plan.blocked {
            return Err(ModsError::Rejected(plan.warnings.iter().map(|w| w.code.clone()).collect::<Vec<_>>().join(", ")));
        }
        let mod_id = format!("m{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
        let name = opts.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or(plan.name.clone());
        let row = ModRow {
            id: mod_id.clone(),
            name,
            version: plan.version.clone(),
            kind: plan.kind,
            category: plan.category,
            source_hash: info.source_hash.clone(),
            installed_at: now_ms(),
            enabled: !opts.disabled,
            load_order: 0,
            backup_id: None,
            author: info.author.clone(),
            warnings: plan.warnings.clone(),
            preview: a.preview.clone(),
        };
        let r = self.install_rows(&layout, &dir, row, &a.pending, staging_id).await;
        match r {
            Ok(m) => {
                ins(&self.staged).remove(staging_id);
                let _ = std::fs::remove_dir_all(&dir);
                Ok(m)
            }
            Err(e) => Err(e),
        }
    }

    /// Store payloads, insert the rows, write (7–9), register (10). Rolls everything back on error.
    async fn install_rows(&self, layout: &Layout, stage: &Path, mut row: ModRow, pending: &[Pending], op_id: &str) -> Result<ModInfo> {
        let mod_id = row.id.clone();
        let store = layout.store().join(&mod_id);
        let res: Result<Option<String>> = async {
            for p in pending.iter().filter(|p| p.op == "put") {
                let (src, h) = (p.source.as_ref(), p.hash.as_ref());
                if let (Some(src), Some(h)) = (src, h) {
                    let dst = blob_path(layout, &mod_id, h);
                    if !dst.exists() {
                        std::fs::create_dir_all(&store).map_err(ModsError::io(&store))?;
                        std::fs::copy(join_rel(stage, src)?, &dst).map_err(ModsError::io(&dst))?;
                    }
                }
            }
            let rows: Vec<FileRow> = pending
                .iter()
                .map(|p| FileRow { mod_id: mod_id.clone(), target: p.target.clone(), kind: p.kind, hash: p.hash.clone(), op: p.op.clone(), value: p.value.clone() })
                .collect();
            let targets: BTreeSet<String> = rows.iter().map(|r| r.target.clone()).collect();
            {
                let db = ins(&self.db);
                db.begin()?;
                row.load_order = db.next_load_order()?;
                let r = db.insert_mod(&row).and_then(|_| db.put_files(&rows));
                if let Err(e) = r {
                    db.rollback();
                    return Err(e);
                }
            }
            if !row.enabled {
                ins(&self.db).commit()?;
                return Ok(None);
            }
            self.progress(op_id, Some(&mod_id), 7, StepState::Running, Some(format!("{} targets", targets.len())));
            let engine = self.engine(layout);
            let excluded = ins(&self.temp_disabled).clone();
            let tx = engine.transact(&targets, &excluded, Guard::Own { reason: format!("install mod {}", row.name) }).await;
            match tx {
                Ok(rep) => {
                    self.progress(op_id, Some(&mod_id), 9, StepState::Ok, Some(format!("{} writes verified", rep.ops)));
                    let db = ins(&self.db);
                    db.set_backup(&mod_id, rep.backup_id.as_deref())?;
                    db.commit()?;
                    Ok(rep.backup_id)
                }
                Err(e) => {
                    ins(&self.db).rollback();
                    Err(e)
                }
            }
        }
        .await;
        match res {
            Ok(backup) => {
                if let Some(b) = &backup {
                    let _ = self.core.backups.pin(b, &format!("mod:{mod_id}"));
                }
                self.progress(op_id, Some(&mod_id), 10, StepState::Ok, None);
                self.changed(&mod_id, ModChangeKind::Installed, backup);
                self.list()?.into_iter().find(|m| m.id == mod_id).ok_or_else(|| ModsError::NotFound(mod_id))
            }
            Err(e) => {
                let _ = std::fs::remove_dir_all(&store);
                self.progress(op_id, Some(&mod_id), 8, StepState::RolledBack, Some(e.to_string()));
                Err(match e {
                    ModsError::RolledBack(_) | ModsError::Core(_) => e,
                    other => ModsError::RolledBack(other.to_string()),
                })
            }
        }
    }

    pub fn discard(&self, staging_id: &str) {
        if let Some(s) = ins(&self.staged).remove(staging_id) {
            let _ = std::fs::remove_dir_all(s.dir);
        }
    }

    // ================================================================ change installed mods

    /// DB change + reconcile of `targets` as one transaction (DB rolled back on failure).
    async fn change(&self, reason: &str, targets: BTreeSet<String>, f: impl FnOnce(&Db) -> Result<()>) -> Result<Option<String>> {
        let layout = self.layout()?;
        {
            let db = ins(&self.db);
            db.begin()?;
            if let Err(e) = f(&db) {
                db.rollback();
                return Err(e);
            }
        }
        let engine = self.engine(&layout);
        let excluded = ins(&self.temp_disabled).clone();
        match engine.transact(&targets, &excluded, Guard::Own { reason: reason.into() }).await {
            Ok(r) => {
                ins(&self.db).commit()?;
                Ok(r.backup_id)
            }
            Err(e) => {
                ins(&self.db).rollback();
                Err(e)
            }
        }
    }

    fn targets_of(&self, mod_id: &str) -> Result<BTreeSet<String>> {
        Ok(ins(&self.db).files_of(mod_id)?.into_iter().map(|r| r.target).collect())
    }

    fn require(&self, mod_id: &str) -> Result<ModRow> {
        ins(&self.db).get(mod_id)?.ok_or_else(|| ModsError::NotFound(mod_id.into()))
    }

    pub async fn uninstall(&self, mod_id: &str) -> Result<()> {
        let _op = self.op.lock().await;
        let m = self.require(mod_id)?;
        let targets = self.targets_of(mod_id)?;
        let id = mod_id.to_string();
        self.progress(mod_id, Some(mod_id), 7, StepState::Running, None);
        let backup = self.change(&format!("uninstall mod {}", m.name), targets, |db| db.delete_mod(&id)).await;
        match backup {
            Ok(b) => {
                if let Some(old) = &m.backup_id {
                    let _ = self.core.backups.unpin(old, &format!("mod:{mod_id}"));
                }
                if let Ok(l) = self.layout() {
                    let _ = std::fs::remove_dir_all(l.store().join(mod_id));
                }
                self.progress(mod_id, Some(mod_id), 10, StepState::Ok, None);
                self.changed(mod_id, ModChangeKind::Uninstalled, b);
                Ok(())
            }
            Err(e) => {
                self.progress(mod_id, Some(mod_id), 8, StepState::RolledBack, Some(e.to_string()));
                Err(e)
            }
        }
    }

    pub async fn toggle(&self, mod_id: &str, on: bool) -> Result<ModInfo> {
        let _op = self.op.lock().await;
        let m = self.require(mod_id)?;
        if m.enabled != on {
            let targets = self.targets_of(mod_id)?;
            let id = mod_id.to_string();
            let b = self.change(&format!("{} mod {}", if on { "enable" } else { "disable" }, m.name), targets, |db| db.set_enabled(&id, on)).await?;
            self.changed(mod_id, if on { ModChangeKind::Enabled } else { ModChangeKind::Disabled }, b);
        }
        self.list()?.into_iter().find(|x| x.id == mod_id).ok_or_else(|| ModsError::NotFound(mod_id.into()))
    }

    /// `ids[0]` = highest priority. Re-applies every target two or more mods share.
    pub async fn set_load_order(&self, ids: Vec<String>) -> Result<Vec<ModInfo>> {
        let _op = self.op.lock().await;
        let shared = shared_targets(&ins(&self.db))?;
        let mut full: Vec<String> = ids.clone();
        // Internal mods keep their place above user mods (profile overrides) unless listed.
        for m in ins(&self.db).mods()? {
            if !full.contains(&m.id) {
                full.push(m.id);
            }
        }
        if let Some(i) = full.iter().position(|x| x == PROFILE_OVERRIDES) {
            let p = full.remove(i);
            full.insert(0, p);
        }
        self.change("mods load order", shared, |db| db.set_load_order(&full)).await?;
        (self.emit)(EV_CHANGED, serde_json::json!({}));
        self.list()
    }

    pub fn conflicts(&self) -> Result<Vec<Conflict>> {
        let mut v = conflicts_of(&ins(&self.db))?;
        if let Ok(l) = self.layout() {
            for c in &mut v {
                c.display = l.display(&c.target);
            }
        }
        Ok(v)
    }

    /// The user picks the winner of one target (`None` = back to load order).
    pub async fn conflict_pick(&self, target: &str, mod_id: Option<String>) -> Result<Vec<Conflict>> {
        let _op = self.op.lock().await;
        let t = target.to_string();
        self.change("mods conflict choice", [target.to_string()].into(), |db| db.set_pick(&t, mod_id.as_deref())).await?;
        (self.emit)(EV_CHANGED, serde_json::json!({}));
        self.conflicts()
    }

    // ================================================================ pureLevel

    /// Mods PLAY must disable on a server with `pure_level` (and weapon edits off private servers).
    pub fn compat(&self, pure_level: u8, server_key: Option<&str>) -> Result<CompatReport> {
        let private = server_key.is_some_and(|k| self.settings().private_servers.iter().any(|p| p == k));
        let mut allowed = Vec::new();
        let mut blocked = Vec::new();
        for m in ins(&self.db).mods()?.into_iter().filter(|m| m.enabled) {
            let item = |reason: &str| CompatItem { mod_id: m.id.clone(), name: m.name.clone(), category: m.category, reason: reason.into(), confidence: self.rules.confidence(m.category) };
            if !self.rules.allowed(pure_level, m.category) {
                blocked.push(item("pure_level"));
            } else if m.kind == ModKind::WeaponsEdit && !private {
                blocked.push(item("private_server"));
            } else {
                allowed.push(item("ok"));
            }
        }
        let conflicts = conflicts_of(&ins(&self.db))?.iter().filter(|c| !c.same).count() as u32;
        Ok(CompatReport { pure_level, allowed, blocked, conflicts })
    }

    /// PLAY step 4: disables `blocked` for this session. Files are captured by the caller
    /// (`temp_change_files`), so core's session revert puts them back after `GameExited`.
    pub async fn session_disable(&self, blocked: &[String], capture: impl AsyncCapture) -> Result<usize> {
        let _op = self.op.lock().await;
        let layout = self.layout()?;
        let engine = self.engine(&layout);
        let mut targets = BTreeSet::new();
        for id in blocked {
            targets.extend(self.targets_of(id)?);
        }
        let targets = engine.expand(&targets)?;
        engine.record_bases(&targets).await?;
        let phys = engine.physical(&targets)?;
        capture.capture(phys.clone()).await?;
        let mut excluded = ins(&self.temp_disabled).clone();
        excluded.extend(blocked.iter().cloned());
        engine.transact(&targets, &excluded, Guard::External(&phys)).await?;
        *ins(&self.temp_disabled) = excluded;
        for id in blocked {
            self.changed(id, ModChangeKind::TemporarilyDisabled, None);
        }
        Ok(blocked.len())
    }

    /// After `GameExited` core restores the session's backups; the mods are back.
    pub fn session_restored(&self) {
        let ids: Vec<String> = ins(&self.temp_disabled).drain().collect();
        for id in ids {
            self.changed(&id, ModChangeKind::Restored, None);
        }
    }

    // ================================================================ value mods (editors)

    /// Creates/updates an internal values mod. `None` removes a value. Returns the targets changed.
    async fn upsert_values(&self, mod_id: &str, name: &str, kind: ModKind, values: Vec<(String, String, Option<String>)>, top: bool) -> Result<()> {
        let mut targets = BTreeSet::new();
        let mut put = Vec::new();
        let mut del = Vec::new();
        for (file, key, v) in values {
            let t = Target::val(&file, &key);
            crate::detect::check_target(&t)?;
            targets.insert(t.clone());
            match v {
                Some(v) => put.push(FileRow { mod_id: mod_id.into(), target: t, kind: TargetKind::XmlValue, hash: None, op: "set".into(), value: Some(v) }),
                None => del.push(t),
            }
        }
        if targets.is_empty() {
            return Ok(());
        }
        let exists = ins(&self.db).get(mod_id)?;
        let existed = exists.is_some();
        let (id, name2) = (mod_id.to_string(), name.to_string());
        let rules_cat = put.iter().map(|r| self.rules.classify(&Target::parse(&r.target).map(|t| t.file).unwrap_or_default())).max().unwrap_or(Category::Graphics);
        let b = self
            .change(&format!("{name}: values"), targets, move |db| {
                if !existed {
                    let order = db.next_load_order()? + if top { 1_000_000 } else { 0 };
                    db.insert_mod(&ModRow {
                        id: id.clone(),
                        name: name2,
                        version: None,
                        kind,
                        category: rules_cat,
                        source_hash: String::new(),
                        installed_at: now_ms(),
                        enabled: true,
                        load_order: order,
                        backup_id: None,
                        author: None,
                        warnings: Vec::new(),
                        preview: None,
                    })?;
                }
                db.delete_files(&id, &del)?;
                db.put_files(&put)?;
                if db.files_of(&id)?.is_empty() {
                    db.delete_mod(&id)?;
                } else {
                    let cat = db
                        .files_of(&id)?
                        .iter()
                        .map(|r| crate::rules::PureRules::embedded().classify(&Target::parse(&r.target).map(|t| t.file).unwrap_or_default()))
                        .max()
                        .unwrap_or(Category::Graphics);
                    db.set_category(&id, cat)?;
                }
                Ok(())
            })
            .await?;
        let gone = ins(&self.db).get(mod_id)?.is_none();
        self.changed(mod_id, if gone { ModChangeKind::Uninstalled } else if !existed { ModChangeKind::Installed } else { ModChangeKind::Updated }, b);
        Ok(())
    }

    fn edited(&self, mod_id: &str) -> Result<HashMap<String, String>> {
        Ok(ins(&self.db).files_of(mod_id)?.into_iter().filter_map(|r| r.value.map(|v| (r.target, v))).collect())
    }

    /// Game value text of a data file (the base when we have one, else the file / game copy).
    async fn base_and_current(&self, layout: &Layout, file: &str) -> Result<(String, String)> {
        let engine = self.engine(layout);
        let (current, base) = engine.value_text(file).await?;
        let base_text = match base.and_then(|b| b.hash) {
            Some(h) => engine.base_text(&h)?,
            None => current.clone(),
        };
        Ok((base_text, current))
    }

    // ================================================================ graphics

    pub fn visual_schema(&self) -> Result<GraphicsSchema> {
        let applied: HashSet<String> = ins(&self.db).mods()?.into_iter().filter(|m| m.id.starts_with(PRESET_PREFIX) && m.enabled).map(|m| m.id[PRESET_PREFIX.len()..].to_string()).collect();
        let mut presets = rules::presets();
        for p in &mut presets {
            p.applied = applied.contains(&p.id);
        }
        Ok(GraphicsSchema {
            visualsettings: serde_json::from_str(l911_files::schema::VISUALSETTINGS_JSON)?,
            timecycle: serde_json::from_str(rules::TIMECYCLE_SCHEMA)?,
            weather: serde_json::from_str(rules::WEATHER_SCHEMA)?,
            presets,
        })
    }

    pub async fn graphics_doc(&self, file_id: &str) -> GraphicsDoc {
        match self.graphics_doc_inner(file_id).await {
            Ok(d) => d,
            Err(e) => GraphicsDoc { file: file_id.into(), available: false, error: Some(e.into()), values: Vec::new() },
        }
    }

    async fn graphics_doc_inner(&self, file_id: &str) -> Result<GraphicsDoc> {
        let layout = self.layout()?;
        let file = graphics_file(file_id)?;
        let (base, current) = self.base_and_current(&layout, &file).await?;
        let edited = self.edited(EDIT_GRAPHICS)?;
        let fmt = val_fmt(&file);
        let keys: Vec<String> = if file_id == "visualsettings" {
            let mut seen = HashSet::new();
            l911_files::visual::parse_vs(&base).into_iter().map(|e| e.key).filter(|k| seen.insert(k.to_ascii_lowercase())).collect()
        } else if file_id == "weather" {
            let s: serde_json::Value = serde_json::from_str(rules::WEATHER_SCHEMA)?;
            let weathers: Vec<String> = s["weathers"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default();
            let params: Vec<String> = s["params"].as_array().map(|a| a.iter().filter_map(|v| v["key"].as_str().map(str::to_string)).collect()).unwrap_or_default();
            weathers.iter().flat_map(|w| params.iter().map(move |p| format!("{w}/{p}"))).collect()
        } else {
            let s: serde_json::Value = serde_json::from_str(rules::TIMECYCLE_SCHEMA)?;
            let params: Vec<String> = s["params"].as_array().map(|a| a.iter().filter_map(|v| v["key"].as_str().map(str::to_string)).collect()).unwrap_or_default();
            ["GLOBAL", "URBAN"].iter().flat_map(|r| params.iter().map(move |p| format!("{r}/{p}"))).collect()
        };
        let mut values = Vec::new();
        for k in keys {
            let Some(b) = get_value(fmt, &file, &base, &k)? else { continue };
            let c = get_value(fmt, &file, &current, &k)?.unwrap_or_else(|| b.clone());
            values.push(GraphicsValue { edited: edited.get(&Target::val(&file, &k)).cloned(), key: k, base: b, current: c });
        }
        Ok(GraphicsDoc { file: file_id.into(), available: true, error: None, values })
    }

    pub async fn visual_apply(&self, changes: Vec<GraphicsChange>) -> Result<()> {
        let _op = self.op.lock().await;
        let mut vals = Vec::new();
        for c in changes {
            let file = graphics_file(&c.file)?;
            if let Some(v) = &c.value {
                if v.trim().is_empty() || !v.split_whitespace().all(|t| t.parse::<f64>().is_ok() || t == "true" || t == "false") {
                    return Err(ModsError::Invalid(format!("{}: {v:?} is not a number", c.key)));
                }
            }
            vals.push((file, c.key, c.value));
        }
        self.upsert_values(EDIT_GRAPHICS, "Graphics editor", ModKind::GraphicsEdit, vals, false).await
    }

    /// Applies (`on`) or removes a preset. Values are computed from the game values (`mul`).
    pub async fn preset_apply(&self, id: &str, on: bool) -> Result<()> {
        let _op = self.op.lock().await;
        let preset = rules::presets().into_iter().find(|p| p.id == id).ok_or_else(|| ModsError::NotFound(format!("preset {id}")))?;
        let mod_id = format!("{PRESET_PREFIX}{id}");
        if !on {
            let m = ins(&self.db).get(&mod_id)?;
            if m.is_some() {
                let targets = self.targets_of(&mod_id)?;
                let mid = mod_id.clone();
                let b = self.change(&format!("remove preset {id}"), targets, move |db| db.delete_mod(&mid)).await?;
                self.changed(&mod_id, ModChangeKind::Uninstalled, b);
            }
            return Ok(());
        }
        let layout = self.layout()?;
        let mut vals = Vec::new();
        let mut texts: HashMap<String, String> = HashMap::new();
        for ch in &preset.changes {
            let file = graphics_file(&ch.file)?;
            if !texts.contains_key(&file) {
                let (base, _) = self.base_and_current(&layout, &file).await?;
                texts.insert(file.clone(), base);
            }
            let base = get_value(val_fmt(&file), &file, &texts[&file], &ch.key)?.ok_or_else(|| ModsError::NotFound(format!("{} › {}", ch.file, ch.key)))?;
            let v = if ch.op == "mul" { mul_value(&base, ch.value) } else { fmt_num(ch.value) };
            vals.push((file, ch.key.clone(), Some(v)));
        }
        self.upsert_values(&mod_id, &preset.name.en, ModKind::GraphicsPreset, vals, false).await
    }

    // ================================================================ weapons

    pub async fn weapons(&self) -> WeaponsView {
        let private_servers = self.settings().private_servers;
        let edits_enabled = ins(&self.db).get(EDIT_WEAPONS).ok().flatten().is_some_and(|m| m.enabled);
        match self.weapons_inner().await {
            Ok(weapons) => WeaponsView { available: true, error: None, weapons, private_servers, edits_enabled },
            Err(e) => WeaponsView { available: false, error: Some(e.into()), weapons: Vec::new(), private_servers, edits_enabled },
        }
    }

    async fn weapons_inner(&self) -> Result<Vec<WeaponInfo>> {
        let layout = self.layout()?;
        let (base, _) = self.base_and_current(&layout, WEAPONS_FILE).await?;
        let edited = self.edited(EDIT_WEAPONS)?;
        let stats = rules::weapon_stats();
        let doc = crate::xmledit::Doc::parse(&base)?;
        let (items, _) = doc.select("//Item[@type='CWeaponInfo']")?;
        let mut out = Vec::new();
        for id in items {
            let child = |n: &str| doc.nodes[id].children.iter().find(|c| doc.nodes[**c].name == n).and_then(|c| doc.text_of(*c)).filter(|s| !s.is_empty());
            let Some(name) = child("Name") else { continue };
            let mut st = Vec::new();
            for s in &stats {
                let Some(c) = doc.nodes[id].children.iter().find(|c| doc.nodes[**c].name == s.key) else { continue };
                let Some(v) = doc.nodes[*c].attr("value") else { continue };
                let key = format!("{name}/{}", s.key);
                st.push(WeaponStat { edited: edited.get(&Target::val(WEAPONS_FILE, &key)).cloned(), key: s.key.clone(), base: v.value.clone(), min: s.min, max: s.max });
            }
            out.push(WeaponInfo { model: child("Model"), audio: child("Audio"), group: child("Group"), damage_type: child("DamageType"), name, stats: st });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }

    /// Stat edits: refused unless local play or the server is in "My private servers".
    pub async fn weapon_apply(&self, ctx: WeaponContext, changes: Vec<WeaponChange>) -> Result<()> {
        let private = ctx.server_key.as_ref().is_some_and(|k| self.settings().private_servers.contains(k));
        if !ctx.local && !private {
            return Err(ModsError::Locked("weapon stats can only be edited for local play or a server in 'My private servers'".into()));
        }
        let _op = self.op.lock().await;
        let defs = rules::weapon_stats();
        let mut vals = Vec::new();
        for c in changes {
            if !c.weapon.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_') {
                return Err(ModsError::Invalid(format!("weapon {:?}", c.weapon)));
            }
            let def = defs.iter().find(|d| d.key == c.stat).ok_or_else(|| ModsError::Invalid(format!("stat {}", c.stat)))?;
            if let Some(v) = &c.value {
                let n: f64 = v.trim().parse().map_err(|_| ModsError::Invalid(format!("{v:?} is not a number")))?;
                if !(def.min..=def.max).contains(&n) {
                    return Err(ModsError::Invalid(format!("{}: {n} outside {}..{}", c.stat, def.min, def.max)));
                }
            }
            vals.push((WEAPONS_FILE.to_string(), format!("{}/{}", c.weapon, c.stat), c.value.map(|v| fmt_num(v.trim().parse::<f64>().unwrap_or_default()))));
        }
        self.upsert_values(EDIT_WEAPONS, "Weapon stats", ModKind::WeaponsEdit, vals, false).await
    }

    pub async fn weapon_preview(&self, weapon: &str) -> Result<WeaponPreview> {
        use base64::Engine as _;
        let layout = self.layout()?;
        let w = self.weapons_inner().await?.into_iter().find(|w| w.name == weapon).ok_or_else(|| ModsError::NotFound(weapon.into()))?;
        let model = w.model.clone().ok_or_else(|| ModsError::NotFound(format!("{weapon} has no model")))?;
        let ix = self.asset_index(&layout).await.ok_or_else(|| ModsError::NotFound("game asset index (sidecar)".into()))?;
        let (arc, entry) = ix.find(&format!("{}.ydr", model.to_ascii_lowercase())).ok_or_else(|| ModsError::NotFound(format!("{model}.ydr")))?;
        let gta = layout.gta.clone().ok_or_else(|| ModsError::NotFound("GTA V folder".into()))?;
        let out = layout.cache().join("preview").join(format!("{}.glb", model.to_ascii_lowercase()));
        if let Some(d) = out.parent() {
            std::fs::create_dir_all(d).map_err(ModsError::io(d))?;
        }
        let info = self.archives.ydr_to_glb(&join_rel(&gta, &arc)?, &entry, &out).await?;
        let bytes = std::fs::read(&out).map_err(ModsError::io(&out))?;
        Ok(WeaponPreview { weapon: weapon.into(), model, glb_base64: base64::engine::general_purpose::STANDARD.encode(bytes), meshes: info.meshes, vertices: info.vertices, triangles: info.triangles })
    }

    // ================================================================ profiles

    fn builtin_profiles(&self) -> Vec<Profile> {
        let vs_default = |key: &str, f: f64| -> Option<VisualChange> {
            let s: serde_json::Value = serde_json::from_str(l911_files::schema::VISUALSETTINGS_JSON).ok()?;
            let d = s["keys"].as_array()?.iter().find(|k| k["key"] == key)?["default"].as_f64()?;
            Some(VisualChange { key: key.into(), value: fmt_num(d * f) })
        };
        let x = |k: &str, v: &str| XmlChange { key: k.into(), value: v.into() };
        let mk = |id: &str, name: &str, kind: ProfileKind, s: Vec<XmlChange>, v: Vec<VisualChange>| Profile {
            id: id.into(),
            name: name.into(),
            kind,
            mods: Vec::new(),
            settings_overrides: s,
            visual_overrides: v,
            builtin: true,
            keep_mods: true,
            source: None,
            active: false,
            screenshots: Vec::new(),
        };
        let auto = self.core.settings.load::<PerfAutoProfile>().unwrap_or_default();
        let schemas = l911_files::schema::Schemas::embedded();
        let auto_settings: Vec<XmlChange> = auto
            .values
            .iter()
            .filter_map(|(k, v)| {
                let def = schemas.setting(&format!("graphics/{k}")).or_else(|| schemas.setting(k))?;
                let val = match def.value_type {
                    l911_files::schema::ValueType::Bool => (if *v != 0.0 { "true" } else { "false" }).to_string(),
                    l911_files::schema::ValueType::Float => format!("{v:.6}"),
                    _ => format!("{}", v.round() as i64),
                };
                Some(XmlChange { key: def.path.clone(), value: val })
            })
            .collect();
        let mut auto_p = mk("auto", "Auto", ProfileKind::Performance, auto_settings, Vec::new());
        auto_p.source = Some("perf_auto".into());
        vec![
            mk(
                "performance",
                "Performance",
                ProfileKind::Performance,
                vec![
                    x("graphics/ShadowQuality", "1"),
                    x("graphics/ReflectionQuality", "0"),
                    x("graphics/GrassQuality", "0"),
                    x("graphics/PostFX", "1"),
                    x("graphics/MSAA", "0"),
                    x("graphics/LodScale", "0.700000"),
                ],
                Vec::new(),
            ),
            mk("balanced", "Balanced", ProfileKind::Play, Vec::new(), Vec::new()),
            mk(
                "cinematic",
                "Cinematic",
                ProfileKind::Photo,
                vec![x("graphics/PostFX", "3"), x("graphics/DoF", "true"), x("graphics/MotionBlurStrength", "0.200000")],
                [vs_default("distantlights.size", 1.1), vs_default("distantlights.streetlight.HDRIntensity", 1.2)].into_iter().flatten().collect(),
            ),
            auto_p,
        ]
    }

    pub fn profiles(&self) -> Result<Vec<Profile>> {
        let active = self.settings().active_profile;
        let shots = self.data.join("screenshots");
        let mut v = self.builtin_profiles();
        v.extend(ins(&self.db).profiles()?);
        for p in &mut v {
            p.active = active.as_deref() == Some(p.id.as_str());
            if let Ok(rd) = std::fs::read_dir(shots.join(&p.id)) {
                let mut s: Vec<String> = rd.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".png")).collect();
                s.sort_by(|a, b| b.cmp(a));
                p.screenshots = s;
            }
        }
        Ok(v)
    }

    /// Saves a user profile (`id` empty = new; mods empty + not keep = "current enabled mods").
    pub fn profile_save(&self, mut p: Profile) -> Result<Profile> {
        if p.name.trim().is_empty() {
            return Err(ModsError::Invalid("profile name".into()));
        }
        if self.builtin_profiles().iter().any(|b| b.id == p.id) {
            return Err(ModsError::Invalid("built-in profiles cannot be changed".into()));
        }
        if p.id.is_empty() {
            p.id = format!("p{}", &uuid::Uuid::new_v4().simple().to_string()[..10]);
        }
        if p.mods.is_empty() && !p.keep_mods {
            p.mods = ins(&self.db).mods()?.into_iter().filter(|m| m.enabled && !is_internal(&m.id)).map(|m| m.id).collect();
        }
        p.builtin = false;
        ins(&self.db).save_profile(&p)?;
        Ok(p)
    }

    pub fn profile_delete(&self, id: &str) -> Result<()> {
        ins(&self.db).delete_profile(id)?;
        if self.settings().active_profile.as_deref() == Some(id) {
            self.core.settings.update::<ModsSettings>(|s| s.active_profile = None)?;
        }
        Ok(())
    }

    pub fn profile_bind(&self, server_key: &str, profile_id: Option<String>) -> Result<()> {
        self.core.settings.update::<ModsSettings>(|s| match profile_id {
            Some(p) => {
                s.server_profiles.insert(server_key.into(), p);
            }
            None => {
                s.server_profiles.remove(server_key);
            }
        })?;
        Ok(())
    }

    /// One transaction: backup → disable mods not in the profile → enable its mods → overrides → verify.
    pub async fn profile_activate(&self, id: &str) -> Result<Profile> {
        let _op = self.op.lock().await;
        let p = self.profiles()?.into_iter().find(|p| p.id == id).ok_or_else(|| ModsError::NotFound(format!("profile {id}")))?;
        let mods = ins(&self.db).mods()?;
        let mut flips: Vec<(String, bool)> = Vec::new();
        if !p.keep_mods {
            for m in mods.iter().filter(|m| !is_internal(&m.id)) {
                let want = p.mods.contains(&m.id);
                if want != m.enabled {
                    flips.push((m.id.clone(), want));
                }
            }
        }
        let mut targets: BTreeSet<String> = self.targets_of(PROFILE_OVERRIDES)?;
        for (m, _) in &flips {
            targets.extend(self.targets_of(m)?);
        }
        let mut rows = Vec::new();
        for c in &p.settings_overrides {
            rows.push(FileRow { mod_id: PROFILE_OVERRIDES.into(), target: Target::val(SETTINGS_FILE, &c.key), kind: TargetKind::XmlValue, hash: None, op: "set".into(), value: Some(c.value.clone()) });
        }
        for c in &p.visual_overrides {
            rows.push(FileRow { mod_id: PROFILE_OVERRIDES.into(), target: Target::val(VS_FILE, &c.key), kind: TargetKind::XmlValue, hash: None, op: "set".into(), value: Some(c.value.clone()) });
        }
        targets.extend(rows.iter().map(|r| r.target.clone()));
        let has_overrides = !rows.is_empty();
        let existed = ins(&self.db).get(PROFILE_OVERRIDES)?.is_some();
        let pname = p.name.clone();
        let b = self
            .change(&format!("activate profile {}", p.name), targets, move |db| {
                for (m, on) in &flips {
                    db.set_enabled(m, *on)?;
                }
                if existed {
                    db.delete_mod(PROFILE_OVERRIDES)?;
                }
                if has_overrides {
                    db.insert_mod(&ModRow {
                        id: PROFILE_OVERRIDES.into(),
                        name: format!("Profile: {pname}"),
                        version: None,
                        kind: ModKind::GraphicsPreset,
                        category: Category::Graphics,
                        source_hash: String::new(),
                        installed_at: now_ms(),
                        enabled: true,
                        load_order: db.next_load_order()? + 2_000_000,
                        backup_id: None,
                        author: None,
                        warnings: Vec::new(),
                        preview: None,
                    })?;
                    db.put_files(&rows)?;
                }
                Ok(())
            })
            .await?;
        if let Some(b) = &b {
            let _ = self.core.backups.pin(b, &format!("profile:{id}"));
        }
        self.core.settings.update::<ModsSettings>(|s| s.active_profile = Some(id.to_string()))?;
        self.core.events.publish(CoreEvent::ProfileActivated { profile_id: id.into() });
        (self.emit)(EV_CHANGED, serde_json::json!({ "profile_id": id }));
        self.emit_active();
        self.profiles()?.into_iter().find(|p| p.id == id).ok_or_else(|| ModsError::NotFound(id.into()))
    }

    // ================================================================ FiveM updated

    /// FiveM restores `citizen\` on update: re-apply every target that lives there.
    pub async fn reapply_citizen(&self) -> Result<usize> {
        let _op = self.op.lock().await;
        let targets: BTreeSet<String> = ins(&self.db)
            .all_files()?
            .into_iter()
            .map(|r| r.target)
            .filter(|t| t.starts_with("file:app/citizen/") || t.starts_with("val:app/citizen/"))
            .collect();
        if targets.is_empty() {
            return Ok(0);
        }
        let layout = self.layout()?;
        let engine = self.engine(&layout);
        let excluded = ins(&self.temp_disabled).clone();
        engine.transact(&targets, &excluded, Guard::Own { reason: "re-apply mods after a FiveM update".into() }).await?;
        self.core.events.publish(CoreEvent::Notify { level: NotifyLevel::Info, title: "mods.reapplied".into(), message: format!("{} changes re-applied after the FiveM update", targets.len()) });
        Ok(targets.len())
    }

    // ================================================================ Repair (docs/requests/repair.md)

    /// Read-only health for Repair's `mods.broken` / `mods.conflicts` checks.
    pub async fn health(&self) -> Result<ModsHealth> {
        let _op = self.op.lock().await;
        let layout = self.layout()?;
        let excluded = ins(&self.temp_disabled).clone();
        let found = self.engine(&layout).check(&excluded)?;
        let names: HashMap<String, String> = ins(&self.db).mods()?.into_iter().map(|m| (m.id, m.name)).collect();
        let mut broken: Vec<BrokenMod> = Vec::new();
        for (mod_id, target, reason) in found {
            if broken.iter().any(|b| b.mod_id == mod_id) {
                continue;
            }
            let name = names.get(&mod_id).cloned().unwrap_or_else(|| mod_id.clone());
            broken.push(BrokenMod { mod_id, name, reason: reason.into(), target: layout.display(&target) });
        }
        let unresolved_conflicts = conflicts_of(&ins(&self.db))?.iter().filter(|c| !c.same && !c.picked).count() as u32;
        Ok(ModsHealth { broken, unresolved_conflicts })
    }

    /// `ModChanged { mod_id: "*" }` from Repair: FiveM was reset (`Uninstalled`) or the reset was
    /// undone (`Restored`). Re-syncs `mods.db` with what is on disk.
    ///
    /// Reset: `mods\`, `plugins\` and `citizen\` are clean again, so every mod with a target in
    /// `FiveM.app` is marked off (no file writes there), and the bases recorded for `FiveM.app` are
    /// forgotten (the clean files become the new base). Parts of those mods in `CitizenFX` (left
    /// alone by the reset) are put back to base through the normal backed-up transaction. The
    /// state before is saved under the reset's backup id for the undo.
    /// Undo: Repair put the old files back, so the saved state is restored as it was.
    pub async fn resync(&self, kind: ModChangeKind, backup_id: Option<String>) -> Result<Vec<String>> {
        let _op = self.op.lock().await;
        let key = backup_id.clone().unwrap_or_else(|| "latest".into());
        match kind {
            ModChangeKind::Uninstalled => {
                let (off, cfx_targets) = {
                    let db = ins(&self.db);
                    let mut off = Vec::new();
                    let mut cfx = BTreeSet::new();
                    for m in db.mods()?.into_iter().filter(|m| m.enabled) {
                        let files = db.files_of(&m.id)?;
                        if files.iter().any(|f| !f.target.starts_with("file:cfx/") && !f.target.starts_with("val:cfx/")) {
                            cfx.extend(files.into_iter().map(|f| f.target).filter(|t| t.starts_with("file:cfx/") || t.starts_with("val:cfx/")));
                            off.push(m.id);
                        }
                    }
                    (off, cfx)
                };
                let saved = ResyncState {
                    enabled: off.clone(),
                    bases: ["file:app/", "arc:", "fbase:app/", "dir:app/"].iter().map(|p| ins(&self.db).base_rows_like(p)).collect::<Result<Vec<_>>>()?.concat(),
                    archives: ins(&self.db).archives()?,
                };
                let json = serde_json::to_string(&saved).map_err(|e| ModsError::Invalid(e.to_string()))?;
                let ids = off.clone();
                let forget = saved.bases.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>();
                let archives = saved.archives.iter().map(|(p, _)| p.clone()).collect::<Vec<_>>();
                self.change("mods: FiveM was reset by Repair", cfx_targets, move |db| {
                    db.save_resync(&key, &json)?;
                    for id in &ids {
                        db.set_enabled(id, false)?;
                    }
                    for k in &forget {
                        db.delete_base(k)?;
                    }
                    for a in &archives {
                        db.delete_archive(a)?;
                    }
                    Ok(())
                })
                .await?;
                for id in &off {
                    self.changed(id, ModChangeKind::Disabled, backup_id.clone());
                }
                (self.emit)(EV_CHANGED, serde_json::json!({ "resync": "reset" }));
                Ok(off)
            }
            ModChangeKind::Restored => {
                let saved = {
                    let db = ins(&self.db);
                    match db.take_resync(&key)? {
                        Some(j) => Some(serde_json::from_str::<ResyncState>(&j).map_err(|e| ModsError::Invalid(e.to_string()))?),
                        None => None,
                    }
                };
                let Some(saved) = saved else {
                    (self.emit)(EV_CHANGED, serde_json::json!({ "resync": "restored" }));
                    return Ok(Vec::new());
                };
                {
                    let db = ins(&self.db);
                    db.begin()?;
                    let r = (|| -> Result<()> {
                        for (k, b) in &saved.bases {
                            db.replace_base(k, b)?;
                        }
                        for (p, created) in &saved.archives {
                            db.set_archive(p, *created)?;
                        }
                        for id in &saved.enabled {
                            if db.get(id)?.is_some() {
                                db.set_enabled(id, true)?;
                            }
                        }
                        Ok(())
                    })();
                    match r {
                        Ok(()) => db.commit()?,
                        Err(e) => {
                            db.rollback();
                            return Err(e);
                        }
                    }
                }
                for id in &saved.enabled {
                    self.changed(id, ModChangeKind::Enabled, backup_id.clone());
                }
                (self.emit)(EV_CHANGED, serde_json::json!({ "resync": "restored" }));
                Ok(saved.enabled)
            }
            _ => Ok(Vec::new()),
        }
    }

    // ================================================================ settings

    pub fn get_settings(&self) -> ModsSettings {
        self.settings()
    }

    pub fn save_settings(&self, s: ModsSettings) -> Result<ModsSettings> {
        self.core.settings.save(&s)?;
        Ok(s)
    }

    /// Server profile for PLAY step 5.
    pub fn profile_for(&self, server_key: Option<&str>) -> Option<String> {
        server_key.and_then(|k| self.settings().server_profiles.get(k).cloned())
    }
}

/// Files capture for PLAY (implemented over `PreflightCtx::temp_change_files`).
#[l911_core::async_trait]
pub trait AsyncCapture: Send {
    async fn capture(self, paths: Vec<PathBuf>) -> Result<()>;
}

pub fn is_internal(id: &str) -> bool {
    id == PROFILE_OVERRIDES
}

fn shared_targets(db: &Db) -> Result<BTreeSet<String>> {
    let mut count: BTreeMap<String, u32> = BTreeMap::new();
    for r in db.all_files()? {
        *count.entry(r.target).or_default() += 1;
    }
    Ok(count.into_iter().filter(|(_, n)| *n > 1).map(|(t, _)| t).collect())
}

/// What a Repair reset changed in `mods.db`, kept for its undo.
#[derive(serde::Serialize, serde::Deserialize)]
struct ResyncState {
    enabled: Vec<String>,
    bases: Vec<(String, crate::db::Base)>,
    archives: Vec<(String, bool)>,
}

pub fn conflicts_of(db: &Db) -> Result<Vec<Conflict>> {
    let mods: HashMap<String, ModRow> = db.mods()?.into_iter().map(|m| (m.id.clone(), m)).collect();
    let picks: HashMap<String, String> = db.picks()?.into_iter().collect();
    let mut by: BTreeMap<String, Vec<FileRow>> = BTreeMap::new();
    for r in db.all_files()? {
        by.entry(r.target.clone()).or_default().push(r);
    }
    let mut out = Vec::new();
    for (t, rows) in by.into_iter().filter(|(_, r)| r.len() > 1) {
        let mut ms: Vec<ConflictMod> = rows
            .iter()
            .filter_map(|r| {
                let m = mods.get(&r.mod_id)?;
                Some(ConflictMod { mod_id: m.id.clone(), name: m.name.clone(), load_order: m.load_order, enabled: m.enabled, value: r.value.clone().or_else(|| r.hash.clone().map(|h| format!("#{}", &h[..8.min(h.len())]))) })
            })
            .collect();
        ms.sort_by_key(|m| std::cmp::Reverse(m.load_order));
        let kind = rows[0].kind;
        let picked = picks.get(&t).filter(|p| ms.iter().any(|m| &m.mod_id == *p && m.enabled)).cloned();
        let winner = picked.clone().or_else(|| ms.iter().find(|m| m.enabled).map(|m| m.mod_id.clone()));
        let first = rows.iter().map(|r| (r.op.clone(), r.hash.clone(), r.value.clone())).next();
        let same = rows.iter().all(|r| Some((r.op.clone(), r.hash.clone(), r.value.clone())) == first);
        out.push(Conflict { display: t.clone(), target: t, target_kind: kind, mods: ms, winner, picked: picked.is_some(), same, mergeable: kind == TargetKind::XmlValue });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_files() {
        assert_eq!(mul_value("1.0 2.5 x 3", 2.0), "2.0 5.0 x 6");
        assert_eq!(mul_value("1.0000 0.5000", 1.5), "1.5000 0.7500");
        assert_eq!(fmt_num(0.1 + 0.2), "0.3");
        assert_eq!(graphics_file("timecycle:w_clear").unwrap(), "app/citizen/common/data/timecycle/w_clear.xml");
        assert!(graphics_file("timecycle:../x").is_err());
    }
}
