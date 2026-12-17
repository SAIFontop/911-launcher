//! File index, baseline and the six file states (SYSTEM.md 2.2 "الفهرس" / "حالة الملف").
//!
//! - The index knows `path, size, mtime` of every tracked file; a BLAKE3 hash is computed only when
//!   needed (size equal but mtime differs from the baseline, or a backup/compare asks), then cached
//!   by `(size, mtime)`.
//! - **Baseline** = hashes of `FiveM.app` minus `data\ logs\ crashes\ mods\ plugins\` and the files
//!   FiveM rewrites on each launch (see [`crate::roots`]). Stored in `<app>\files\baseline.json`.
//! - State precedence: `original` (hash = baseline) > `corrupt` > `managed` > `modified` / `foreign`.
//!   A file FiveM itself ships empty (e.g. `citizen\streaming_surrogate.rpf`) is therefore `original`.

use crate::error::{FilesError, Result};
use crate::roots::{rel_ci, Roots, CITIZENFX_STORE_DIRS, FIVEM_READONLY_DIRS, FIVEM_VOLATILE_FILES};
use crate::text::FileKind;
use crate::validate::{validate_ini, validate_xml, Severity};
use l911_core::fsutil::{hash_file, mtime_ms, write_json_atomic};
use l911_core::now_ms;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock};

const BASELINE_FORMAT: u32 = 1;
/// Parse checks for `corrupt` only run on text files up to this size.
const CORRUPT_PARSE_LIMIT: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum FileState {
    Original,
    Modified,
    Missing,
    Foreign,
    Corrupt,
    Managed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct BaselineEntry {
    /// Path relative to FiveM.app with its real case, `/` separated.
    pub rel: String,
    pub size: u64,
    pub mtime: i64,
    pub hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Baseline {
    pub format: u32,
    pub created_at: i64,
    /// `citizen\version.txt` at creation.
    pub fivem_version: Option<String>,
    /// `user` (asked once) or `fivem_update` (automatic refresh).
    pub reason: String,
    /// Key = lowercase relative path.
    pub files: BTreeMap<String, BaselineEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct BaselineInfo {
    pub exists: bool,
    pub created_at: Option<i64>,
    pub fivem_version: Option<String>,
    pub reason: Option<String>,
    pub files: u32,
    pub total_size: u64,
    /// The user was already asked (answered yes or "not now"): do not ask again.
    pub asked: bool,
}

/// Why a file is `corrupt`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum CorruptReason {
    Empty,
    BadXml,
    BadIni,
    BadRpfHeader,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct FileStatus {
    pub path: PathBuf,
    pub exists: bool,
    /// `None` = outside the tracked scope (user config, FiveM caches, GTA folder) and not corrupt.
    pub state: Option<FileState>,
    /// Inside the baseline scope.
    pub tracked: bool,
    pub size: Option<u64>,
    pub mtime: Option<i64>,
    pub baseline_hash: Option<String>,
    pub corrupt: Option<CorruptReason>,
    pub managed_by: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct StateCounts {
    pub original: u32,
    pub modified: u32,
    pub missing: u32,
    pub foreign: u32,
    pub corrupt: u32,
    pub managed: u32,
}

impl StateCounts {
    fn add(&mut self, s: FileState) {
        match s {
            FileState::Original => self.original += 1,
            FileState::Modified => self.modified += 1,
            FileState::Missing => self.missing += 1,
            FileState::Foreign => self.foreign += 1,
            FileState::Corrupt => self.corrupt += 1,
            FileState::Managed => self.managed += 1,
        }
    }
}

/// Result of a full scan: counts + every non-original file (for the tree badges and the summary).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ScanSummary {
    pub scanned_at: i64,
    pub counts: StateCounts,
    pub changed: Vec<ChangedFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ChangedFile {
    pub path: PathBuf,
    pub state: FileState,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Persisted {
    #[serde(default)]
    baseline_asked: bool,
    /// mod id → paths it installed (from the backup manifest of its `ModChanged` event).
    #[serde(default)]
    managed: BTreeMap<String, Vec<PathBuf>>,
}

pub struct Index {
    dir: PathBuf,
    roots: RwLock<Option<Roots>>,
    baseline: RwLock<Option<Baseline>>,
    persisted: Mutex<Persisted>,
    /// lowercase path → (size, mtime, hash)
    hashes: Mutex<HashMap<String, (u64, i64, String)>>,
    summary: RwLock<ScanSummary>,
}

/// Case- and separator-insensitive key of a path (Windows semantics).
pub fn key(p: &Path) -> String {
    p.to_string_lossy().replace('/', "\\").to_lowercase()
}

impl Index {
    /// `dir` = the section's own data folder (`<app>\files`).
    pub fn open(dir: &Path) -> Result<Index> {
        fs::create_dir_all(dir).map_err(FilesError::io(dir))?;
        let baseline = match fs::read(dir.join("baseline.json")) {
            Ok(b) => match serde_json::from_slice::<Baseline>(&b) {
                Ok(bl) if bl.format == BASELINE_FORMAT => Some(bl),
                Ok(_) => None,
                Err(e) => {
                    tracing::warn!(%e, "baseline.json unreadable; a new baseline will be asked for");
                    None
                }
            },
            Err(_) => None,
        };
        let persisted = fs::read(dir.join("state.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Ok(Index {
            dir: dir.to_path_buf(),
            roots: RwLock::new(None),
            baseline: RwLock::new(baseline),
            persisted: Mutex::new(persisted),
            hashes: Mutex::new(HashMap::new()),
            summary: RwLock::new(ScanSummary::default()),
        })
    }

    pub fn set_roots(&self, roots: Roots) {
        *self.roots.write().unwrap_or_else(|e| e.into_inner()) = Some(roots);
    }

    pub fn roots(&self) -> Option<Roots> {
        self.roots.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn require_roots(&self) -> Result<Roots> {
        self.roots().ok_or_else(|| FilesError::Core(l911_core::CoreError::FiveMNotFound("paths not discovered".into())))
    }

    fn save_persisted(&self, p: &Persisted) -> Result<()> {
        Ok(write_json_atomic(&self.dir.join("state.json"), p)?)
    }

    // ---------------------------------------------------------------- baseline

    pub fn baseline_info(&self) -> BaselineInfo {
        let asked = self.persisted.lock().unwrap_or_else(|e| e.into_inner()).baseline_asked;
        match &*self.baseline.read().unwrap_or_else(|e| e.into_inner()) {
            Some(b) => BaselineInfo {
                exists: true,
                created_at: Some(b.created_at),
                fivem_version: b.fivem_version.clone(),
                reason: Some(b.reason.clone()),
                files: b.files.len() as u32,
                total_size: b.files.values().map(|e| e.size).sum(),
                asked: true,
            },
            None => BaselineInfo { exists: false, created_at: None, fivem_version: None, reason: None, files: 0, total_size: 0, asked },
        }
    }

    pub fn has_baseline(&self) -> bool {
        self.baseline.read().unwrap_or_else(|e| e.into_inner()).is_some()
    }

    /// Hashes the baseline scope now and stores it (blocking; ~1 s per GB).
    pub fn create_baseline(&self, reason: &str) -> Result<BaselineInfo> {
        let roots = self.require_roots()?;
        let mut files = BTreeMap::new();
        for f in walk_scope(&roots, &roots.fivem_app)? {
            let Some(rel) = roots.baseline_rel(&f) else { continue };
            let meta = fs::metadata(&f).map_err(FilesError::io(&f))?;
            let (hash, size) = hash_file(&f)?;
            let mtime = mtime_ms(&meta);
            self.hashes.lock().unwrap_or_else(|e| e.into_inner()).insert(key(&f), (size, mtime, hash.clone()));
            files.insert(rel.to_lowercase(), BaselineEntry { rel, size, mtime, hash });
        }
        let b = Baseline {
            format: BASELINE_FORMAT,
            created_at: now_ms(),
            fivem_version: l911_core::fivem_update::fivem_version(&roots.fivem_app),
            reason: reason.into(),
            files,
        };
        write_json_atomic(&self.dir.join("baseline.json"), &b)?;
        *self.baseline.write().unwrap_or_else(|e| e.into_inner()) = Some(b);
        {
            let mut p = self.persisted.lock().unwrap_or_else(|e| e.into_inner());
            p.baseline_asked = true;
            self.save_persisted(&p)?;
        }
        Ok(self.baseline_info())
    }

    /// "Not now": remember that the user was asked.
    pub fn dismiss_baseline(&self) -> Result<BaselineInfo> {
        {
            let mut p = self.persisted.lock().unwrap_or_else(|e| e.into_inner());
            p.baseline_asked = true;
            self.save_persisted(&p)?;
        }
        Ok(self.baseline_info())
    }

    fn baseline_entry(&self, rel: &str) -> Option<BaselineEntry> {
        self.baseline.read().unwrap_or_else(|e| e.into_inner()).as_ref()?.files.get(&rel.to_lowercase()).cloned()
    }

    /// Baseline entries whose parent is `dir` and that no longer exist on disk.
    pub fn missing_in(&self, dir: &Path) -> Vec<PathBuf> {
        let Some(roots) = self.roots() else { return vec![] };
        let Some(rel_dir) = rel_ci(dir, &roots.fivem_app) else { return vec![] };
        let prefix = rel_dir.to_string_lossy().replace('\\', "/").to_lowercase();
        let b = self.baseline.read().unwrap_or_else(|e| e.into_inner());
        let Some(b) = b.as_ref() else { return vec![] };
        b.files
            .iter()
            .filter(|(k, _)| match k.rsplit_once('/') {
                Some((parent, _)) => parent == prefix,
                None => prefix.is_empty(),
            })
            .map(|(_, e)| roots.fivem_app.join(e.rel.replace('/', "\\")))
            .filter(|p| !p.exists())
            .collect()
    }

    // ---------------------------------------------------------------- managed (mods)

    pub fn set_managed(&self, mod_id: &str, paths: Vec<PathBuf>) -> Result<()> {
        let mut p = self.persisted.lock().unwrap_or_else(|e| e.into_inner());
        if paths.is_empty() {
            p.managed.remove(mod_id);
        } else {
            p.managed.insert(mod_id.to_string(), paths);
        }
        self.save_persisted(&p)
    }

    pub fn managed_by(&self, path: &Path) -> Option<String> {
        let p = self.persisted.lock().unwrap_or_else(|e| e.into_inner());
        let k = key(path);
        p.managed.iter().find(|(_, paths)| paths.iter().any(|x| key(x) == k)).map(|(id, _)| id.clone())
    }

    // ---------------------------------------------------------------- hashing

    /// Hash of `path`, from the cache when size and mtime did not change.
    pub fn hash(&self, path: &Path, size: u64, mtime: i64) -> Result<String> {
        let k = key(path);
        if let Some((s, m, h)) = self.hashes.lock().unwrap_or_else(|e| e.into_inner()).get(&k) {
            if *s == size && *m == mtime {
                return Ok(h.clone());
            }
        }
        let (h, s) = hash_file(path)?;
        self.hashes.lock().unwrap_or_else(|e| e.into_inner()).insert(k, (s, mtime, h.clone()));
        Ok(h)
    }

    pub fn forget(&self, path: &Path) {
        self.hashes.lock().unwrap_or_else(|e| e.into_inner()).remove(&key(path));
    }

    // ---------------------------------------------------------------- status

    pub fn status(&self, path: &Path) -> Result<FileStatus> {
        let roots = self.require_roots()?;
        let meta = fs::metadata(path).ok().filter(|m| m.is_file());
        let rel = roots.baseline_rel(path);
        let base = rel.as_deref().and_then(|r| self.baseline_entry(r));
        let managed_by = self.managed_by(path);
        let has_baseline = self.has_baseline();
        let mut st = FileStatus {
            path: path.to_path_buf(),
            exists: meta.is_some(),
            state: None,
            tracked: rel.is_some(),
            size: meta.as_ref().map(|m| m.len()),
            mtime: meta.as_ref().map(mtime_ms),
            baseline_hash: base.as_ref().map(|b| b.hash.clone()),
            corrupt: None,
            managed_by: managed_by.clone(),
        };
        let Some(meta) = meta else {
            if base.is_some() || managed_by.is_some() {
                st.state = Some(FileState::Missing);
            }
            return Ok(st);
        };
        let (size, mtime) = (meta.len(), mtime_ms(&meta));
        if let Some(b) = &base {
            if b.size == size && (b.mtime == mtime || self.hash(path, size, mtime)? == b.hash) {
                st.state = Some(FileState::Original);
                return Ok(st);
            }
        }
        st.corrupt = corrupt_reason(path, size);
        st.state = if st.corrupt.is_some() {
            Some(FileState::Corrupt)
        } else if managed_by.is_some() {
            Some(FileState::Managed)
        } else if base.is_some() {
            Some(FileState::Modified)
        } else if has_baseline && in_foreign_scope(&roots, path) {
            Some(FileState::Foreign)
        } else {
            None
        };
        Ok(st)
    }

    /// Walks the whole tracked scope (FiveM.app minus caches, CitizenFX) and refreshes the summary.
    pub fn scan(&self) -> Result<ScanSummary> {
        let roots = self.require_roots()?;
        let mut counts = StateCounts::default();
        let mut changed = Vec::new();
        let mut files = walk_scope(&roots, &roots.fivem_app)?;
        files.extend(walk_scope(&roots, &roots.citizenfx)?);
        for f in files {
            let st = self.status(&f)?;
            if let Some(s) = st.state {
                counts.add(s);
                if s != FileState::Original {
                    changed.push(ChangedFile { path: f, state: s });
                }
            }
        }
        // Missing baseline files.
        let missing: Vec<PathBuf> = {
            let b = self.baseline.read().unwrap_or_else(|e| e.into_inner());
            b.as_ref()
                .map(|b| b.files.values().map(|e| roots.fivem_app.join(e.rel.replace('/', "\\"))).filter(|p| !p.exists()).collect())
                .unwrap_or_default()
        };
        for p in missing {
            counts.add(FileState::Missing);
            changed.push(ChangedFile { path: p, state: FileState::Missing });
        }
        changed.sort_by(|a, b| a.path.cmp(&b.path));
        let s = ScanSummary { scanned_at: now_ms(), counts, changed };
        *self.summary.write().unwrap_or_else(|e| e.into_inner()) = s.clone();
        Ok(s)
    }

    pub fn summary(&self) -> ScanSummary {
        self.summary.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Updates one path in the cached summary (after a write or a watcher event).
    pub fn refresh_path(&self, path: &Path) -> Option<FileState> {
        self.forget(path);
        let st = self.status(path).ok()?;
        let mut s = self.summary.write().unwrap_or_else(|e| e.into_inner());
        s.changed.retain(|c| key(&c.path) != key(path));
        if let Some(state) = st.state.filter(|x| *x != FileState::Original) {
            s.changed.push(ChangedFile { path: path.to_path_buf(), state });
            s.changed.sort_by(|a, b| a.path.cmp(&b.path));
        }
        // Recount from the list + original count is approximate until the next scan.
        let mut counts = StateCounts { original: s.counts.original, ..Default::default() };
        for c in &s.changed {
            counts.add(c.state);
        }
        s.counts = counts;
        st.state
    }

    /// Number of non-original files at or below `dir`.
    pub fn changes_below(&self, dir: &Path) -> u32 {
        let k = key(dir);
        let prefix = format!("{}\\", k.trim_end_matches('\\'));
        self.summary.read().unwrap_or_else(|e| e.into_inner()).changed.iter().filter(|c| key(&c.path).starts_with(&prefix)).count() as u32
    }
}

/// Files below `root` that the index tracks (skips FiveM caches/logs and our temp files).
fn walk_scope(roots: &Roots, root: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    if !root.is_dir() {
        return Ok(out);
    }
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let rd = match fs::read_dir(&dir) {
            Ok(rd) => rd,
            Err(e) => {
                tracing::debug!(%e, dir = %dir.display(), "skipping unreadable dir");
                continue;
            }
        };
        for e in rd.flatten() {
            let p = e.path();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                let name = e.file_name().to_string_lossy().to_lowercase();
                if (dir == roots.fivem_app && FIVEM_READONLY_DIRS.contains(&name.as_str())) || (dir == roots.citizenfx && CITIZENFX_STORE_DIRS.contains(&name.as_str())) {
                    continue;
                }
                stack.push(p);
            } else if ft.is_file() && !e.file_name().to_string_lossy().contains(".l911tmp-") {
                out.push(p);
            }
        }
    }
    out.sort();
    Ok(out)
}

/// Inside FiveM.app, outside its caches and launch-volatile files: where unknown files are `foreign`.
fn in_foreign_scope(roots: &Roots, path: &Path) -> bool {
    let Some(rel) = rel_ci(path, &roots.fivem_app) else { return false };
    let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect();
    match parts.as_slice() {
        [] => false,
        [only] => !FIVEM_VOLATILE_FILES.contains(&only.as_str()) && !only.ends_with(".log"),
        [first, ..] => !FIVEM_READONLY_DIRS.contains(&first.as_str()),
    }
}

/// `corrupt` rule: an empty data file (XML/META/INI/CFG/visualsettings/JSON/RPF/GTA resource),
/// unparsable XML/META/INI, or an RPF without the `RPF7` magic. Empty text, logs, lock files and
/// unknown binaries are normal.
pub fn corrupt_reason(path: &Path, size: u64) -> Option<CorruptReason> {
    let kind = FileKind::of(path);
    if size == 0 {
        let data = !matches!(kind, FileKind::Text | FileKind::Binary | FileKind::Lua | FileKind::Js);
        return data.then_some(CorruptReason::Empty);
    }
    match kind {
        FileKind::Rpf => {
            use std::io::Read;
            let mut magic = [0u8; 4];
            let ok = fs::File::open(path).and_then(|mut f| f.read_exact(&mut magic)).is_ok();
            // 0x52504637 little-endian = "7FPR"
            (!ok || magic != *b"7FPR").then_some(CorruptReason::BadRpfHeader)
        }
        FileKind::Xml | FileKind::Meta | FileKind::Ini if size <= CORRUPT_PARSE_LIMIT => {
            let bytes = fs::read(path).ok()?;
            if crate::text::looks_binary(&bytes) {
                // Binary META (PSO/RBF) lives under .meta names too; not our call.
                return None;
            }
            let text = crate::text::decode(&bytes).text;
            let issues = if kind == FileKind::Ini { validate_ini(&text, None) } else { validate_xml(&text) };
            issues.iter().any(|i| i.severity == Severity::Error).then_some(if kind == FileKind::Ini { CorruptReason::BadIni } else { CorruptReason::BadXml })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) struct Fake {
        pub _tmp: tempfile::TempDir,
        pub roots: Roots,
        pub index: Index,
    }

    pub(crate) fn fake() -> Fake {
        let tmp = tempfile::tempdir().unwrap();
        let app = tmp.path().join("FiveM").join("FiveM.app");
        let cfx = tmp.path().join("Roaming").join("CitizenFX");
        for d in ["citizen/common/data", "data/cache", "logs", "crashes", "mods", "plugins"] {
            fs::create_dir_all(app.join(d)).unwrap();
        }
        fs::create_dir_all(&cfx).unwrap();
        fs::write(app.join("adhesive.dll"), b"MZ dll").unwrap();
        fs::write(app.join("citizen/version.txt"), b"1268100116").unwrap();
        fs::write(app.join("citizen/common/data/gameconfig.xml"), b"<a><b/></a>").unwrap();
        fs::write(app.join("citizen/streaming_surrogate.rpf"), b"").unwrap();
        fs::write(app.join("citizen/keep.ini"), b"[x]\r\na=1\r\n").unwrap();
        fs::write(app.join("CitizenFX.ini"), b"[Game]\r\n").unwrap();
        fs::write(app.join("data/cache/blob"), b"cache").unwrap();
        fs::write(cfx.join("gta5_settings.xml"), b"<Settings></Settings>").unwrap();
        let roots = Roots { fivem_app: app, citizenfx: cfx, gta: None, gta_cl2: None };
        let index = Index::open(&tmp.path().join("911").join("files")).unwrap();
        index.set_roots(roots.clone());
        Fake { _tmp: tmp, roots, index }
    }

    fn state(f: &Fake, rel: &str) -> Option<FileState> {
        f.index.status(&f.roots.fivem_app.join(rel)).unwrap().state
    }

    #[test]
    fn six_states_on_fake_install() {
        let f = fake();
        let app = f.roots.fivem_app.clone();
        assert!(!f.index.baseline_info().exists);
        let info = f.index.create_baseline("user").unwrap();
        assert_eq!(info.files, 5, "dll, version, gameconfig, surrogate, keep.ini (CitizenFX.ini and data/ excluded)");
        assert_eq!(info.fivem_version.as_deref(), Some("1268100116"));
        // mtimes are compared in ms: make sure rewrites below get a different one.
        std::thread::sleep(std::time::Duration::from_millis(30));

        // original — including the 0-byte file FiveM ships.
        assert_eq!(state(&f, "adhesive.dll"), Some(FileState::Original));
        assert_eq!(state(&f, "citizen/streaming_surrogate.rpf"), Some(FileState::Original));

        // modified: same size, different content (forces the hash path) and different size.
        fs::write(app.join("adhesive.dll"), b"MZ DLL").unwrap();
        assert_eq!(state(&f, "adhesive.dll"), Some(FileState::Modified));
        fs::write(app.join("citizen/version.txt"), b"1").unwrap();
        assert_eq!(state(&f, "citizen/version.txt"), Some(FileState::Modified));

        // missing
        fs::remove_file(app.join("citizen/keep.ini")).unwrap();
        assert_eq!(state(&f, "citizen/keep.ini"), Some(FileState::Missing));
        assert_eq!(f.index.missing_in(&app.join("citizen")), vec![app.join("citizen").join("keep.ini")]);

        // foreign: a file nobody shipped, in citizen\ and in mods\
        fs::write(app.join("citizen/common/data/visualsettings.dat"), b"a 1\r\n").unwrap();
        assert_eq!(state(&f, "citizen/common/data/visualsettings.dat"), Some(FileState::Foreign));
        fs::write(app.join("mods/update.rpf"), b"7FPR....").unwrap();
        assert_eq!(state(&f, "mods/update.rpf"), Some(FileState::Foreign));

        // corrupt: broken XML in a baseline file, empty file, RPF with a bad header
        fs::write(app.join("citizen/common/data/gameconfig.xml"), b"<a><b></a>").unwrap();
        let st = f.index.status(&app.join("citizen/common/data/gameconfig.xml")).unwrap();
        assert_eq!((st.state, st.corrupt), (Some(FileState::Corrupt), Some(CorruptReason::BadXml)));
        fs::write(app.join("mods/x.rpf"), b"PK\x03\x04").unwrap();
        assert_eq!(f.index.status(&app.join("mods/x.rpf")).unwrap().corrupt, Some(CorruptReason::BadRpfHeader));
        fs::write(app.join("mods/empty.meta"), b"").unwrap();
        assert_eq!(f.index.status(&app.join("mods/empty.meta")).unwrap().corrupt, Some(CorruptReason::Empty));

        // managed: installed by a mod
        f.index.set_managed("mod-1", vec![app.join("mods/update.rpf")]).unwrap();
        let st = f.index.status(&app.join("mods/update.rpf")).unwrap();
        assert_eq!((st.state, st.managed_by.as_deref()), (Some(FileState::Managed), Some("mod-1")));

        // untracked: user config and FiveM caches have no state unless corrupt
        assert_eq!(f.index.status(&f.roots.citizenfx.join("gta5_settings.xml")).unwrap().state, None);
        assert_eq!(state(&f, "data/cache/blob"), None);
        assert_eq!(state(&f, "CitizenFX.ini"), None);
        // FiveM's LevelDB store and empty logs/locks are normal, and the store is not scanned.
        fs::create_dir_all(f.roots.citizenfx.join("kvs")).unwrap();
        fs::write(f.roots.citizenfx.join("kvs/LOCK"), b"").unwrap();
        fs::write(f.roots.citizenfx.join("kvs/000533.log"), b"").unwrap();
        fs::write(f.roots.citizenfx.join("empty.log"), b"").unwrap();
        assert_eq!(f.index.status(&f.roots.citizenfx.join("empty.log")).unwrap().corrupt, None);
        assert_eq!(f.index.status(&f.roots.citizenfx.join("kvs/LOCK")).unwrap().corrupt, None);

        let s = f.index.scan().unwrap();
        assert!(!s.changed.iter().any(|c| c.path.to_string_lossy().contains("kvs")), "{s:#?}");
        assert_eq!(s.counts.original, 1, "{s:#?}"); // only the surrogate is untouched
        assert_eq!(s.counts.modified, 2);
        assert_eq!(s.counts.missing, 1);
        assert_eq!(s.counts.foreign, 1, "{s:#?}");
        assert_eq!(s.counts.corrupt, 3);
        assert_eq!(s.counts.managed, 1);
        assert_eq!(f.index.changes_below(&app.join("citizen")), 4);
    }

    #[test]
    fn baseline_asked_once_and_persisted() {
        let f = fake();
        assert!(!f.index.baseline_info().asked);
        f.index.dismiss_baseline().unwrap();
        let again = Index::open(&f.index.dir).unwrap();
        assert!(again.baseline_info().asked);
        assert!(!again.baseline_info().exists);
    }
}
