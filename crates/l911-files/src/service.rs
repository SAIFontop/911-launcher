//! The files section as plain Rust (no Tauri types), so every flow is testable on a temp dir.

use crate::error::{FilesError, Result};
use crate::index::{BaselineInfo, FileState, FileStatus, Index, ScanSummary};
use crate::roots::{Access, RootInfo, RootKind, Roots};
use crate::schema::{Gta5Schema, Schemas, VsSchema};
use crate::sidecar::{RpfExtracted, RpfListing, Sidecar, SidecarConfig, SidecarInfo};
use crate::text::{self, Encoding, Eol, FileKind, MAX_TEXT_BYTES};
use crate::validate::{validate, ValidationReport};
use crate::visual::{self, VisualChange, VisualEntry, VisualKind};
use crate::watch::{FileWatcher, SelfWrites, Shared, WatchLog, WatchPage};
use l911_core::backup::{BackupSummary, RestoreReport};
use l911_core::events::{CoreEvent, ModChangeKind};
use l911_core::fsutil::{hash_file, mtime_ms, write_atomic};
use l911_core::{Core, ErrorPayload};
use serde::{Deserialize, Serialize};
use serde_json::json;
use specta::Type;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

/// Source of the original `visualsettings.dat` inside the GTA install (read-only).
pub const VS_ARCHIVE: &str = "update\\update.rpf";
pub const VS_ENTRY: &str = "common/data/visualsettings.dat";

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct Overview {
    pub roots: Vec<RootInfo>,
    pub baseline: BaselineInfo,
    pub summary: ScanSummary,
    pub sidecar: SidecarInfo,
    pub game_running: bool,
    pub watching: bool,
    pub paths_error: Option<ErrorPayload>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct TreeNode {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: Option<u64>,
    pub mtime: Option<i64>,
    pub kind: Option<FileKind>,
    pub state: Option<FileState>,
    /// Directories: non-original files below (from the last scan).
    pub changes: u32,
    pub writable: bool,
    /// A baseline file that is gone (shown greyed).
    pub ghost: bool,
    /// Root nodes only.
    pub root: Option<RootKind>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct TextDoc {
    pub path: PathBuf,
    pub text: String,
    pub encoding: Encoding,
    pub eol: Eol,
    pub size: u64,
    /// BLAKE3 of the bytes on disk; send it back with `write` to detect outside changes.
    pub hash: String,
    pub kind: FileKind,
    pub language: String,
    pub writable: bool,
    pub status: Option<FileStatus>,
    pub report: ValidationReport,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct WriteResult {
    pub path: PathBuf,
    /// `None` when the content was identical (nothing written).
    pub backup_id: Option<String>,
    pub hash: String,
    pub size: u64,
    pub report: ValidationReport,
    pub state: Option<FileState>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct DiffResult {
    pub path: PathBuf,
    pub backup_id: String,
    pub backup_created_at: i64,
    pub backup_reason: String,
    /// Content in the backup; `None` = the file did not exist then.
    pub before: Option<String>,
    /// Content now; `None` = the file does not exist now.
    pub after: Option<String>,
    pub before_hash: Option<String>,
    pub after_hash: Option<String>,
    pub binary: bool,
    pub language: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct VisualDoc {
    pub kind: VisualKind,
    pub path: PathBuf,
    pub exists: bool,
    pub hash: Option<String>,
    pub entries: Vec<VisualEntry>,
    /// `visualsettings` only: the original can be copied from the game (needs the sidecar).
    pub can_create: bool,
    pub writable: bool,
    pub backup_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct SchemaBundle {
    pub gta5_settings: Gta5Schema,
    pub visualsettings: VsSchema,
}

pub struct FilesService {
    pub core: Arc<Core>,
    pub index: Arc<Index>,
    pub schemas: RwLock<Schemas>,
    pub log: Arc<WatchLog>,
    pub self_writes: Arc<SelfWrites>,
    pub sidecar: Sidecar,
    watcher: Mutex<Option<FileWatcher>>,
    extract_dir: PathBuf,
}

fn norm_key(p: &Path) -> String {
    crate::index::key(p)
}

impl FilesService {
    pub fn new(core: Arc<Core>) -> Result<Arc<Self>> {
        let dir = core.dirs.root.join("files");
        let index = Arc::new(Index::open(&dir)?);
        let schemas = Schemas::load(Some(&core.dirs.root.join("schemas")));
        let sidecar = Sidecar::new(SidecarConfig { keys_cache: Some(core.dirs.cache.join("gtaformats")), ..Default::default() });
        let svc = Arc::new(FilesService {
            extract_dir: core.dirs.cache.join("files-extract"),
            core,
            index,
            schemas: RwLock::new(schemas),
            log: Arc::new(WatchLog::default()),
            self_writes: Arc::new(SelfWrites::default()),
            sidecar,
            watcher: Mutex::new(None),
        });
        svc.refresh_roots();
        Ok(svc)
    }

    /// Re-reads the FiveM paths from core. `None` if FiveM is not found.
    pub fn refresh_roots(&self) -> Option<Roots> {
        let paths = self.core.paths().or_else(|_| self.core.rediscover_paths()).ok()?;
        let roots = Roots::from_paths(&paths);
        if self.index.roots().as_ref() != Some(&roots) {
            self.index.set_roots(roots.clone());
            self.sidecar.set_gta_path(roots.gta.clone().filter(|_| paths.gta_path_valid));
        }
        Some(roots)
    }

    pub fn roots(&self) -> Result<Roots> {
        self.index.roots().or_else(|| self.refresh_roots()).ok_or_else(|| {
            FilesError::Core(l911_core::CoreError::FiveMNotFound(self.core.paths().err().map(|e| e.to_string()).unwrap_or_default()))
        })
    }

    fn schemas(&self) -> Schemas {
        self.schemas.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    // ------------------------------------------------------------------ lifecycle

    /// Starts the watcher, runs the first scan and follows core events. Call inside a tokio runtime.
    pub fn start(self: &Arc<Self>) {
        self.start_watcher();
        let me = self.clone();
        tokio::spawn(async move {
            let s = me.clone();
            let _ = tokio::task::spawn_blocking(move || s.index.scan()).await;
        });
        let mut rx = self.core.events.subscribe();
        let me = self.clone();
        tokio::spawn(async move {
            use tokio::sync::broadcast::error::RecvError;
            loop {
                match rx.recv().await {
                    Ok(ev) => me.on_event(ev).await,
                    Err(RecvError::Lagged(_)) => continue,
                    Err(RecvError::Closed) => return,
                }
            }
        });
    }

    pub fn start_watcher(&self) -> bool {
        let Ok(roots) = self.roots() else { return false };
        let shared = Shared { roots, index: self.index.clone(), log: self.log.clone(), self_writes: self.self_writes.clone(), bus: self.core.events.clone() };
        match FileWatcher::start(shared) {
            Ok(w) => {
                *self.watcher.lock().unwrap_or_else(|e| e.into_inner()) = Some(w);
                true
            }
            Err(e) => {
                tracing::warn!(%e, "file watcher could not start");
                false
            }
        }
    }

    async fn on_event(self: &Arc<Self>, ev: CoreEvent) {
        match ev {
            CoreEvent::FiveMUpdated { new_version, .. } => {
                // FiveM restored its own files: the new install is the new baseline (SYSTEM.md 1.8).
                self.refresh_roots();
                if self.index.has_baseline() {
                    let me = self.clone();
                    let r = tokio::task::spawn_blocking(move || {
                        let info = me.index.create_baseline("fivem_update")?;
                        me.index.scan()?;
                        Ok::<_, FilesError>(info)
                    })
                    .await;
                    match r {
                        Ok(Ok(info)) => tracing::info!(files = info.files, %new_version, "baseline refreshed after FiveM update"),
                        Ok(Err(e)) => tracing::warn!(%e, "baseline refresh failed"),
                        Err(e) => tracing::warn!(%e, "baseline refresh panicked"),
                    }
                }
                if self.watcher.lock().unwrap_or_else(|e| e.into_inner()).is_none() {
                    self.start_watcher();
                }
            }
            CoreEvent::ModChanged { mod_id, kind, backup_id } => {
                let paths = match (kind, backup_id) {
                    (ModChangeKind::Uninstalled, _) => Some(Vec::new()),
                    (ModChangeKind::Installed | ModChangeKind::Updated | ModChangeKind::Enabled, Some(id)) => {
                        self.core.backups.get(&id).ok().map(|b| b.entries.into_iter().map(|e| e.path).collect())
                    }
                    _ => None,
                };
                if let Some(paths) = paths {
                    if let Err(e) = self.index.set_managed(&mod_id, paths) {
                        tracing::warn!(%e, "managed map not saved");
                    }
                    let me = self.clone();
                    let _ = tokio::task::spawn_blocking(move || me.index.scan()).await;
                }
            }
            CoreEvent::GameExited { .. } => {
                let me = self.clone();
                let _ = tokio::task::spawn_blocking(move || me.index.scan()).await;
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------------ overview / tree

    pub async fn overview(&self) -> Overview {
        let roots = self.refresh_roots();
        Overview {
            roots: roots.map(|r| r.list()).unwrap_or_default(),
            baseline: self.index.baseline_info(),
            summary: self.index.summary(),
            sidecar: self.sidecar.info().await,
            game_running: self.core.is_running(),
            watching: self.log.watching.load(std::sync::atomic::Ordering::SeqCst),
            paths_error: self.core.paths().err(),
        }
    }

    /// `None` → the roots; `Some(dir)` → the direct children of `dir` (dirs first, then by name).
    pub fn tree(&self, dir: Option<&Path>) -> Result<Vec<TreeNode>> {
        let roots = self.roots()?;
        let Some(dir) = dir else {
            return Ok(roots
                .list()
                .into_iter()
                .map(|r| TreeNode {
                    name: match r.kind {
                        RootKind::FivemApp => "FiveM.app".into(),
                        RootKind::Citizenfx => "CitizenFX".into(),
                        RootKind::Gta | RootKind::GtaCl2 => r.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "GTA V".into()),
                    },
                    changes: self.index.changes_below(&r.path),
                    path: r.path,
                    is_dir: true,
                    size: None,
                    mtime: None,
                    kind: None,
                    state: None,
                    writable: r.writable,
                    ghost: !r.exists,
                    root: Some(r.kind),
                })
                .collect());
        };
        let (dir, access) = roots.access(dir)?;
        let rd = std::fs::read_dir(&dir).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                FilesError::NotFound(dir.display().to_string())
            } else {
                FilesError::io(&dir)(e)
            }
        })?;
        let mut out = Vec::new();
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.contains(".l911tmp-") {
                continue;
            }
            let path = dir.join(&name);
            let Ok(meta) = e.metadata() else { continue };
            let writable = access == Access::Write && roots.access(&path).map(|(_, a)| a == Access::Write).unwrap_or(false);
            if meta.is_dir() {
                out.push(TreeNode {
                    name,
                    changes: self.index.changes_below(&path),
                    path,
                    is_dir: true,
                    size: None,
                    mtime: Some(mtime_ms(&meta)),
                    kind: None,
                    state: None,
                    writable,
                    ghost: false,
                    root: None,
                });
            } else {
                let state = if access == Access::Write || roots.dir_in_baseline_scope(&dir) { self.index.status(&path).ok().and_then(|s| s.state) } else { None };
                out.push(TreeNode {
                    name,
                    kind: Some(FileKind::of(&path)),
                    path,
                    is_dir: false,
                    size: Some(meta.len()),
                    mtime: Some(mtime_ms(&meta)),
                    state,
                    changes: 0,
                    writable,
                    ghost: false,
                    root: None,
                });
            }
        }
        for missing in self.index.missing_in(&dir) {
            out.push(TreeNode {
                name: missing.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                kind: Some(FileKind::of(&missing)),
                path: missing,
                is_dir: false,
                size: None,
                mtime: None,
                state: Some(FileState::Missing),
                changes: 0,
                writable: false,
                ghost: true,
                root: None,
            });
        }
        out.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        Ok(out)
    }

    pub fn status(&self, path: &Path) -> Result<FileStatus> {
        let roots = self.roots()?;
        let p = roots.check_read(path)?;
        self.index.status(&p)
    }

    // ------------------------------------------------------------------ editor

    pub fn read(&self, path: &Path) -> Result<TextDoc> {
        let roots = self.roots()?;
        let (p, access) = roots.access(path)?;
        let (d, bytes) = text::read_text(&p)?;
        let kind = FileKind::of(&p);
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let report = validate(&name, kind, &d.text, &self.schemas());
        Ok(TextDoc {
            status: self.index.status(&p).ok(),
            hash: blake3::hash(&bytes).to_hex().to_string(),
            size: bytes.len() as u64,
            language: kind.language().into(),
            writable: access == Access::Write,
            path: p,
            text: d.text,
            encoding: d.encoding,
            eol: d.eol,
            kind,
            report,
        })
    }

    pub fn validate(&self, path: &Path, content: &str) -> Result<ValidationReport> {
        let p = Roots::normalize(path)?;
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        Ok(validate(&name, FileKind::of(&p), content, &self.schemas()))
    }

    /// Save = validate → `ensure_can_write` → backup → atomic write → verify (SYSTEM.md 2.2).
    pub fn write(&self, path: &Path, content: &str, force: bool, base_hash: Option<&str>) -> Result<WriteResult> {
        let roots = self.roots()?;
        let p = roots.check_write(path)?;
        if content.len() as u64 > MAX_TEXT_BYTES {
            return Err(FilesError::TooLarge { path: p.display().to_string(), size: content.len() as u64, limit: MAX_TEXT_BYTES });
        }
        let existing = match std::fs::read(&p) {
            Ok(b) => Some(b),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(FilesError::io(&p)(e)),
        };
        if let (Some(b), Some(expected)) = (&existing, base_hash) {
            if blake3::hash(b).to_hex().as_str() != expected {
                return Err(FilesError::Conflict(p.display().to_string()));
            }
        }
        let encoding = existing.as_deref().map(|b| text::decode(b).encoding).unwrap_or(Encoding::Utf8);
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let report = validate(&name, FileKind::of(&p), content, &self.schemas());
        if report.errors > 0 && !force {
            return Err(FilesError::Invalid(report.errors));
        }
        let bytes = text::encode(content, encoding)?;
        let (backup_id, hash) = self.save_bytes(&p, &bytes, existing.as_deref(), &format!("edit {name}"))?;
        Ok(WriteResult { state: self.index.refresh_path(&p), path: p, backup_id, hash, size: bytes.len() as u64, report })
    }

    /// Backup → atomic write → verify; restores the backup if the verification fails.
    /// Returns `(backup id, hash)`; no backup and no write when the bytes are unchanged.
    fn save_bytes(&self, p: &Path, bytes: &[u8], existing: Option<&[u8]>, reason: &str) -> Result<(Option<String>, String)> {
        let hash = blake3::hash(bytes).to_hex().to_string();
        if existing == Some(bytes) {
            return Ok((None, hash));
        }
        self.core.ensure_can_write()?;
        let backup = self.core.backups.capture(&[p.to_path_buf()], reason, "files")?;
        self.self_writes.mark(p);
        write_atomic(p, bytes)?;
        let (on_disk, _) = hash_file(p)?;
        if on_disk != hash {
            self.self_writes.mark(p);
            let _ = self.core.backups.restore(&backup.id, Some(&[p.to_path_buf()]));
            return Err(FilesError::Core(l911_core::CoreError::HashMismatch(p.display().to_string())));
        }
        Ok((Some(backup.id), hash))
    }

    // ------------------------------------------------------------------ backups

    pub fn backups(&self, path: Option<&Path>) -> Result<Vec<BackupSummary>> {
        let p = path.map(Roots::normalize).transpose()?;
        let mut all = self.core.backups.list(None)?;
        if let Some(p) = p {
            let k = norm_key(&p);
            let ids: std::collections::HashSet<String> = all
                .iter()
                .filter_map(|s| self.core.backups.get(&s.id).ok())
                .filter(|b| b.entries.iter().any(|e| norm_key(&e.path) == k || norm_key(&e.path).starts_with(&format!("{k}\\"))))
                .map(|b| b.id)
                .collect();
            all.retain(|s| ids.contains(&s.id));
        }
        Ok(all)
    }

    pub fn diff(&self, backup_id: &str, path: &Path) -> Result<DiffResult> {
        let p = Roots::normalize(path)?;
        let b = self.core.backups.get(backup_id)?;
        let k = norm_key(&p);
        let entry = b.entries.iter().find(|e| norm_key(&e.path) == k).ok_or_else(|| FilesError::NotInBackup(p.display().to_string()))?;
        let mut binary = false;
        let mut load = |bytes: Option<Vec<u8>>| -> Result<Option<String>> {
            match bytes {
                None => Ok(None),
                Some(b) if b.len() as u64 > MAX_TEXT_BYTES || text::looks_binary(&b) => {
                    binary = true;
                    Ok(None)
                }
                Some(b) => Ok(Some(text::decode(&b).text)),
            }
        };
        let before_bytes = match &entry.hash {
            Some(h) => Some(std::fs::read(self.core.backups.object_path(h)).map_err(FilesError::io(self.core.backups.object_path(h)))?),
            None => None,
        };
        let after_bytes = std::fs::read(&p).ok();
        let after_hash = after_bytes.as_ref().map(|b| blake3::hash(b).to_hex().to_string());
        let before = load(before_bytes)?;
        let after = load(after_bytes)?;
        Ok(DiffResult {
            language: FileKind::of(&p).language().into(),
            path: p,
            backup_id: b.id.clone(),
            backup_created_at: b.created_at,
            backup_reason: b.reason.clone(),
            before,
            after,
            before_hash: entry.hash.clone(),
            after_hash,
            binary,
        })
    }

    pub fn restore(&self, backup_id: &str, paths: Option<Vec<PathBuf>>) -> Result<RestoreReport> {
        let roots = self.roots()?;
        let b = self.core.backups.get(backup_id)?;
        let only = match paths {
            Some(ps) => Some(ps.iter().map(|p| roots.check_write(p)).collect::<Result<Vec<_>>>()?),
            None => {
                for e in &b.entries {
                    roots.check_write(&e.path)?;
                }
                None
            }
        };
        for e in &b.entries {
            self.self_writes.mark(&e.path);
        }
        let report = self.core.backups.restore(backup_id, only.as_deref())?;
        for e in &b.entries {
            self.index.refresh_path(&e.path);
        }
        Ok(report)
    }

    // ------------------------------------------------------------------ baseline

    pub fn baseline_create(&self) -> Result<BaselineInfo> {
        self.roots()?;
        let info = self.index.create_baseline("user")?;
        self.index.scan()?;
        Ok(info)
    }

    pub fn baseline_dismiss(&self) -> Result<BaselineInfo> {
        self.index.dismiss_baseline()
    }

    // ------------------------------------------------------------------ visual editors

    pub fn visual_path(&self, kind: VisualKind) -> Result<PathBuf> {
        let r = self.roots()?;
        Ok(match kind {
            VisualKind::Gta5Settings => r.citizenfx.join("gta5_settings.xml"),
            VisualKind::Visualsettings => r.fivem_app.join("citizen").join("common").join("data").join("visualsettings.dat"),
            VisualKind::FivemCfg => r.citizenfx.join("fivem.cfg"),
            VisualKind::CitizenfxIni => r.fivem_app.join("CitizenFX.ini"),
        })
    }

    fn vs_source(&self) -> Option<PathBuf> {
        let r = self.roots().ok()?;
        let p = r.gta?.join(VS_ARCHIVE);
        p.is_file().then_some(p)
    }

    pub fn visual_get(&self, kind: VisualKind) -> Result<VisualDoc> {
        let path = self.visual_path(kind)?;
        let schemas = self.schemas();
        let (exists, hash, entries) = match std::fs::read(&path) {
            Ok(bytes) => {
                let d = text::decode(&bytes);
                (true, Some(blake3::hash(&bytes).to_hex().to_string()), visual::entries(kind, &d.text, &schemas)?)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (false, None, Vec::new()),
            Err(e) => return Err(FilesError::io(&path)(e)),
        };
        Ok(VisualDoc {
            kind,
            can_create: !exists && kind == VisualKind::Visualsettings && self.vs_source().is_some(),
            writable: self.roots()?.check_write(&path).is_ok(),
            path,
            exists,
            hash,
            entries,
            backup_id: None,
        })
    }

    /// Applies `changes` in place (see [`crate::visual`]) and saves through the backup pipeline.
    pub fn visual_set(&self, kind: VisualKind, changes: &[VisualChange], base_hash: Option<&str>) -> Result<VisualDoc> {
        let path = self.visual_path(kind)?;
        let roots = self.roots()?;
        roots.check_write(&path)?;
        let bytes = std::fs::read(&path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                FilesError::NotFound(path.display().to_string())
            } else {
                FilesError::io(&path)(e)
            }
        })?;
        if let Some(expected) = base_hash {
            if blake3::hash(&bytes).to_hex().as_str() != expected {
                return Err(FilesError::Conflict(path.display().to_string()));
            }
        }
        let d = text::decode(&bytes);
        let schemas = self.schemas();
        let new_text = visual::apply(kind, &d.text, changes, &schemas)?;
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let report = validate(&name, FileKind::of(&path), &new_text, &schemas);
        if report.errors > 0 {
            return Err(FilesError::Invalid(report.errors));
        }
        let new_bytes = text::encode(&new_text, d.encoding)?;
        let (backup_id, _) = self.save_bytes(&path, &new_bytes, Some(&bytes), &format!("visual edit {name}"))?;
        self.index.refresh_path(&path);
        let mut doc = self.visual_get(kind)?;
        doc.backup_id = backup_id;
        Ok(doc)
    }

    /// `visualsettings`: copies the game's own file from `update.rpf` (read-only) to
    /// `citizen\common\data\visualsettings.dat` so it can be edited (backup records it as new).
    pub async fn visual_create(&self, kind: VisualKind) -> Result<VisualDoc> {
        if kind != VisualKind::Visualsettings {
            return Err(FilesError::Visual("only visualsettings can be created".into()));
        }
        let target = self.visual_path(kind)?;
        if target.exists() {
            return self.visual_get(kind);
        }
        let src = self.vs_source().ok_or_else(|| FilesError::NotFound(VS_ARCHIVE.into()))?;
        let tmp = self.extract_dir.join("visualsettings.original.dat");
        let _ = std::fs::remove_file(&tmp);
        self.sidecar.call("rpf.extract", json!({ "path": src, "entry": VS_ENTRY, "out": tmp })).await?;
        let bytes = std::fs::read(&tmp).map_err(FilesError::io(&tmp))?;
        self.roots()?.check_write(&target)?;
        let (backup_id, _) = self.save_bytes(&target, &bytes, None, "create visualsettings.dat from the game")?;
        self.index.refresh_path(&target);
        let mut doc = self.visual_get(kind)?;
        doc.backup_id = backup_id;
        Ok(doc)
    }

    pub fn schema_bundle(&self) -> SchemaBundle {
        let s = self.schemas();
        SchemaBundle { gta5_settings: s.gta5, visualsettings: s.vs }
    }

    // ------------------------------------------------------------------ RPF (sidecar)

    pub async fn rpf_list(&self, path: &Path) -> Result<RpfListing> {
        let p = self.roots()?.check_read(path)?;
        self.sidecar.call_as("rpf.list", json!({ "path": p, "recursive": true })).await
    }

    /// Extracts to the app cache (never next to the archive).
    pub async fn rpf_extract(&self, path: &Path, entry: &str) -> Result<RpfExtracted> {
        let p = self.roots()?.check_read(path)?;
        let tag = blake3::hash(format!("{}|{}", norm_key(&p), entry.to_lowercase()).as_bytes()).to_hex().to_string();
        let name = entry.rsplit('/').next().filter(|n| !n.is_empty() && !n.contains(['\\', ':'])).unwrap_or("entry.bin");
        let out = self.extract_dir.join(&tag[..16]).join(name);
        self.sidecar.call_as("rpf.extract", json!({ "path": p, "entry": entry, "out": out })).await
    }

    /// Opens a text entry of an archive read-only in the editor.
    pub async fn rpf_read_text(&self, path: &Path, entry: &str) -> Result<TextDoc> {
        let x = self.rpf_extract(path, entry).await?;
        let out = PathBuf::from(&x.out);
        let (d, bytes) = text::read_text(&out)?;
        let kind = FileKind::of(Path::new(entry));
        let report = validate(entry.rsplit('/').next().unwrap_or(entry), kind, &d.text, &self.schemas());
        Ok(TextDoc {
            path: out,
            hash: blake3::hash(&bytes).to_hex().to_string(),
            size: bytes.len() as u64,
            language: kind.language().into(),
            writable: false,
            status: None,
            text: d.text,
            encoding: d.encoding,
            eol: d.eol,
            kind,
            report,
        })
    }

    pub async fn sidecar_info(&self) -> SidecarInfo {
        self.sidecar.info().await
    }

    // ------------------------------------------------------------------ watcher

    pub fn watch_events(&self, since: u64) -> WatchPage {
        self.log.since(since)
    }
}
