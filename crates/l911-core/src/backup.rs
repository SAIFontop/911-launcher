//! Content-addressed backups (SYSTEM.md 1.6).
//!
//! ```text
//! backups/
//! ├─ objects/ab/abcdef…   one copy per distinct content, named by its BLAKE3 hash
//! └─ manifests/<id>.json  { id, created_at, reason, source, roots, entries:[{path, hash|null, size, mtime}], pinned_by }
//! ```
//! `hash = null` means "the file did not exist": restoring deletes it.
//! Directory roots are restored **exactly**: files that appeared under them after the capture are
//! deleted on restore (they are saved in the pre-restore backup first, so nothing is lost).
//!
//! All methods are blocking; the `*_async` variants run them on tokio's blocking pool.

use crate::error::{CoreError, Result};
use crate::events::{CoreEvent, EventBus};
use crate::fsutil::{self, now_ms};
use crate::game::GameWatcher;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const MANIFEST_FORMAT: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct BackupEntry {
    pub path: PathBuf,
    /// BLAKE3 hex; `None` = the file did not exist at capture time.
    pub hash: Option<String>,
    pub size: u64,
    /// Unix ms.
    pub mtime: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct BackupRoot {
    pub path: PathBuf,
    pub is_dir: bool,
}

/// A manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Backup {
    pub id: String,
    pub created_at: i64,
    pub reason: String,
    /// Who took it: `core`, `files`, `mods`, `repair`, `perf`…
    pub source: String,
    pub roots: Vec<BackupRoot>,
    pub entries: Vec<BackupEntry>,
    /// Owners that keep this backup alive through `gc` (e.g. `mod:<id>`, `profile:<id>`).
    #[serde(default)]
    pub pinned_by: Vec<String>,
    #[serde(default)]
    pub format: u32,
}

/// Light listing row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct BackupSummary {
    pub id: String,
    pub created_at: i64,
    pub reason: String,
    pub source: String,
    pub files: u32,
    pub total_size: u64,
    pub pinned_by: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct RestoreReport {
    pub backup_id: String,
    /// Snapshot of the state just before this restore (restore is itself undoable).
    pub pre_restore_backup_id: String,
    pub written: u32,
    pub deleted: u32,
    pub unchanged: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct VerifyReport {
    pub backup_id: String,
    pub ok: bool,
    pub missing_objects: Vec<String>,
    pub corrupt_objects: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct GcPolicy {
    /// Always keep the newest N backups.
    pub keep_last: u32,
    /// Always keep backups younger than this.
    pub keep_days: u32,
}

impl Default for GcPolicy {
    fn default() -> Self {
        GcPolicy { keep_last: 50, keep_days: 30 }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct GcReport {
    pub manifests_removed: u32,
    pub objects_removed: u32,
    pub bytes_freed: u64,
}

/// Cheap to clone.
#[derive(Clone)]
pub struct BackupStore {
    inner: Arc<Inner>,
}

struct Inner {
    objects: PathBuf,
    manifests: PathBuf,
    game: Option<GameWatcher>,
    bus: Option<EventBus>,
    /// Serializes capture / restore / gc / pin so gc never races a capture.
    op: Mutex<()>,
}

impl BackupStore {
    /// `root` = `backups/`. `game` guards restore; `bus` receives `BackupCreated`.
    pub fn open(root: &Path, game: Option<GameWatcher>, bus: Option<EventBus>) -> Result<Self> {
        let objects = root.join("objects");
        let manifests = root.join("manifests");
        fs::create_dir_all(&objects).map_err(CoreError::io(&objects))?;
        fs::create_dir_all(&manifests).map_err(CoreError::io(&manifests))?;
        Ok(BackupStore { inner: Arc::new(Inner { objects, manifests, game, bus, op: Mutex::new(()) }) })
    }

    /// Where the content with `hash` is stored.
    pub fn object_path(&self, hash: &str) -> PathBuf {
        let prefix = hash.get(..2).unwrap_or("00");
        self.inner.objects.join(prefix).join(hash)
    }

    fn manifest_path(&self, id: &str) -> PathBuf {
        self.inner.manifests.join(format!("{id}.json"))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, ()> {
        self.inner.op.lock().unwrap_or_else(|e| e.into_inner())
    }

    // ---------- capture ----------

    /// Snapshots `paths` (files and/or directories, existing or not).
    pub fn capture(&self, paths: &[PathBuf], reason: &str, source: &str) -> Result<Backup> {
        let _g = self.lock();
        self.capture_locked(paths, reason, source)
    }

    fn capture_locked(&self, paths: &[PathBuf], reason: &str, source: &str) -> Result<Backup> {
        let mut roots = Vec::new();
        let mut files: BTreeMap<PathBuf, ()> = BTreeMap::new();
        let mut missing = Vec::new();
        for p in paths {
            if roots.iter().any(|r: &BackupRoot| &r.path == p) {
                continue;
            }
            match fs::symlink_metadata(p) {
                Ok(m) if m.is_dir() => {
                    roots.push(BackupRoot { path: p.clone(), is_dir: true });
                    for f in fsutil::walk_files(p)? {
                        files.insert(f, ());
                    }
                }
                Ok(_) => {
                    roots.push(BackupRoot { path: p.clone(), is_dir: false });
                    files.insert(p.clone(), ());
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    roots.push(BackupRoot { path: p.clone(), is_dir: false });
                    missing.push(p.clone());
                }
                Err(e) => return Err(CoreError::io(p)(e)),
            }
        }

        let mut entries = Vec::with_capacity(files.len() + missing.len());
        for f in files.keys() {
            entries.push(self.store_file(f)?);
        }
        for m in missing {
            if !files.contains_key(&m) {
                entries.push(BackupEntry { path: m, hash: None, size: 0, mtime: 0 });
            }
        }

        let created_at = monotonic_ms();
        let id = format!("{created_at:013}-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
        let backup = Backup {
            id,
            created_at,
            reason: reason.to_string(),
            source: source.to_string(),
            roots,
            entries,
            pinned_by: Vec::new(),
            format: MANIFEST_FORMAT,
        };
        fsutil::write_json_atomic(&self.manifest_path(&backup.id), &backup)?;
        tracing::info!(id = %backup.id, files = backup.entries.len(), reason, source, "backup captured");
        if let Some(bus) = &self.inner.bus {
            bus.publish(CoreEvent::BackupCreated {
                backup_id: backup.id.clone(),
                reason: backup.reason.clone(),
                files: backup.entries.iter().filter(|e| e.hash.is_some()).count() as u32,
            });
        }
        Ok(backup)
    }

    /// Hashes `file` and stores its content as an object if not already present.
    fn store_file(&self, file: &Path) -> Result<BackupEntry> {
        let meta = fs::metadata(file).map_err(CoreError::io(file))?;
        for _ in 0..3 {
            let (hash, size) = fsutil::hash_file(file)?;
            let obj = self.object_path(&hash);
            if obj.is_file() {
                return Ok(BackupEntry { path: file.to_path_buf(), hash: Some(hash), size, mtime: fsutil::mtime_ms(&meta) });
            }
            let dir = obj.parent().expect("object dir");
            fs::create_dir_all(dir).map_err(CoreError::io(dir))?;
            let tmp = fsutil::temp_sibling(&obj);
            let (copied, csize) = fsutil::copy_hashing(file, &tmp)?;
            if copied != hash {
                // The file changed while we were reading it: try again.
                let _ = fs::remove_file(&tmp);
                continue;
            }
            fsutil::replace_file(&tmp, &obj)?;
            return Ok(BackupEntry { path: file.to_path_buf(), hash: Some(hash), size: csize, mtime: fsutil::mtime_ms(&meta) });
        }
        Err(CoreError::Other(format!("{} keeps changing while being backed up", file.display())))
    }

    // ---------- read ----------

    pub fn get(&self, id: &str) -> Result<Backup> {
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return Err(CoreError::BackupNotFound(id.to_string()));
        }
        let p = self.manifest_path(id);
        let text = match fs::read(&p) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(CoreError::BackupNotFound(id.into())),
            Err(e) => return Err(CoreError::io(&p)(e)),
        };
        serde_json::from_slice(&text).map_err(|e| CoreError::BackupCorrupt(format!("{id}: {e}")))
    }

    fn all(&self) -> Result<Vec<Backup>> {
        let mut out = Vec::new();
        for e in fs::read_dir(&self.inner.manifests).map_err(CoreError::io(&self.inner.manifests))? {
            let e = e.map_err(CoreError::io(&self.inner.manifests))?;
            let name = e.file_name().to_string_lossy().into_owned();
            if let Some(id) = name.strip_suffix(".json") {
                match self.get(id) {
                    Ok(b) => out.push(b),
                    Err(err) => tracing::warn!(%err, "skipping unreadable manifest"),
                }
            }
        }
        out.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.id.cmp(&a.id)));
        Ok(out)
    }

    /// Newest first. With `path`, only backups containing that file (or files under that dir).
    pub fn list(&self, path: Option<&Path>) -> Result<Vec<BackupSummary>> {
        Ok(self
            .all()?
            .into_iter()
            .filter(|b| path.is_none_or(|p| b.entries.iter().any(|e| e.path.starts_with(p))))
            .map(|b| BackupSummary {
                files: b.entries.iter().filter(|e| e.hash.is_some()).count() as u32,
                total_size: b.entries.iter().map(|e| e.size).sum(),
                id: b.id,
                created_at: b.created_at,
                reason: b.reason,
                source: b.source,
                pinned_by: b.pinned_by,
            })
            .collect())
    }

    // ---------- restore ----------

    /// Restores `id` (all of it, or only entries under `only`).
    /// Refuses while the game runs, snapshots the current state first, writes atomically,
    /// and re-hashes every written file.
    pub fn restore(&self, id: &str, only: Option<&[PathBuf]>) -> Result<RestoreReport> {
        if let Some(g) = &self.inner.game {
            g.ensure_not_running()?;
        }
        let _g = self.lock();
        let backup = self.get(id)?;
        let in_scope = |p: &Path| only.is_none_or(|o| o.iter().any(|x| p.starts_with(x)));
        let entries: Vec<&BackupEntry> = backup.entries.iter().filter(|e| in_scope(&e.path)).collect();

        // Every needed object must exist before we touch anything.
        for e in &entries {
            if let Some(h) = &e.hash {
                if !self.object_path(h).is_file() {
                    return Err(CoreError::BackupCorrupt(format!("{id}: object {h} missing")));
                }
            }
        }

        // Directory scopes restored exactly (extra files removed).
        let mut exact_dirs: Vec<PathBuf> = Vec::new();
        for r in backup.roots.iter().filter(|r| r.is_dir) {
            match only {
                None => exact_dirs.push(r.path.clone()),
                Some(o) => {
                    for x in o {
                        if x.starts_with(&r.path) {
                            exact_dirs.push(x.clone());
                        } else if r.path.starts_with(x) {
                            exact_dirs.push(r.path.clone());
                        }
                    }
                }
            }
        }

        // 1. Snapshot of the current state of everything we may change.
        let mut pre_paths: Vec<PathBuf> = exact_dirs.clone();
        pre_paths.extend(entries.iter().map(|e| e.path.clone()));
        let pre = self.capture_locked(&pre_paths, &format!("pre-restore:{id}"), "core")?;

        // 2. Write / delete.
        let mut report = RestoreReport {
            backup_id: id.to_string(),
            pre_restore_backup_id: pre.id,
            written: 0,
            deleted: 0,
            unchanged: 0,
        };
        let wanted: HashSet<&Path> = entries.iter().map(|e| e.path.as_path()).collect();
        for e in &entries {
            match &e.hash {
                None => {
                    if e.path.is_file() {
                        fs::remove_file(&e.path).map_err(CoreError::io(&e.path))?;
                        report.deleted += 1;
                    } else {
                        report.unchanged += 1;
                    }
                }
                Some(h) => {
                    if e.path.is_file() && fsutil::hash_file(&e.path)?.0 == *h {
                        report.unchanged += 1;
                        continue;
                    }
                    self.write_object_to(h, &e.path, e.mtime)?;
                    report.written += 1;
                }
            }
        }
        for dir in &exact_dirs {
            for f in fsutil::walk_files(dir)? {
                if !wanted.contains(f.as_path()) {
                    fs::remove_file(&f).map_err(CoreError::io(&f))?;
                    report.deleted += 1;
                }
            }
        }
        tracing::info!(?report, "backup restored");
        Ok(report)
    }

    fn write_object_to(&self, hash: &str, target: &Path, mtime: i64) -> Result<()> {
        if let Some(dir) = target.parent() {
            fs::create_dir_all(dir).map_err(CoreError::io(dir))?;
        }
        let tmp = fsutil::temp_sibling(target);
        let (copied, _) = fsutil::copy_hashing(&self.object_path(hash), &tmp)?;
        if copied != hash {
            let _ = fs::remove_file(&tmp);
            return Err(CoreError::BackupCorrupt(format!("object {hash} does not match its name")));
        }
        if mtime > 0 {
            if let Ok(f) = fs::OpenOptions::new().write(true).open(&tmp) {
                let t = std::time::UNIX_EPOCH + std::time::Duration::from_millis(mtime as u64);
                let _ = f.set_modified(t);
            }
        }
        fsutil::replace_file(&tmp, target)?;
        if fsutil::hash_file(target)?.0 != hash {
            return Err(CoreError::HashMismatch(target.display().to_string()));
        }
        Ok(())
    }

    // ---------- verify / pin / gc ----------

    /// Re-hashes every object the backup references.
    pub fn verify(&self, id: &str) -> Result<VerifyReport> {
        let b = self.get(id)?;
        let mut missing = Vec::new();
        let mut corrupt = Vec::new();
        let mut seen = HashSet::new();
        for h in b.entries.iter().filter_map(|e| e.hash.as_ref()) {
            if !seen.insert(h.clone()) {
                continue;
            }
            let obj = self.object_path(h);
            if !obj.is_file() {
                missing.push(h.clone());
            } else if fsutil::hash_file(&obj)?.0 != *h {
                corrupt.push(h.clone());
            }
        }
        Ok(VerifyReport { backup_id: b.id, ok: missing.is_empty() && corrupt.is_empty(), missing_objects: missing, corrupt_objects: corrupt })
    }

    /// Keeps `id` alive through `gc` on behalf of `owner` (e.g. `mod:42`).
    pub fn pin(&self, id: &str, owner: &str) -> Result<()> {
        let _g = self.lock();
        let mut b = self.get(id)?;
        if !b.pinned_by.iter().any(|o| o == owner) {
            b.pinned_by.push(owner.to_string());
            fsutil::write_json_atomic(&self.manifest_path(id), &b)?;
        }
        Ok(())
    }

    pub fn unpin(&self, id: &str, owner: &str) -> Result<()> {
        let _g = self.lock();
        let mut b = self.get(id)?;
        let before = b.pinned_by.len();
        b.pinned_by.retain(|o| o != owner);
        if b.pinned_by.len() != before {
            fsutil::write_json_atomic(&self.manifest_path(id), &b)?;
        }
        Ok(())
    }

    /// Removes old manifests (outside both "newest N" and "younger than D days", and not pinned),
    /// then every object no remaining manifest references.
    pub fn gc(&self, policy: GcPolicy) -> Result<GcReport> {
        let _g = self.lock();
        let all = self.all()?;
        let cutoff = now_ms() - policy.keep_days as i64 * 86_400_000;
        let mut report = GcReport::default();
        let mut referenced = HashSet::new();
        for (i, b) in all.iter().enumerate() {
            let keep = !b.pinned_by.is_empty() || i < policy.keep_last as usize || b.created_at >= cutoff;
            if keep {
                referenced.extend(b.entries.iter().filter_map(|e| e.hash.clone()));
            } else {
                let p = self.manifest_path(&b.id);
                fs::remove_file(&p).map_err(CoreError::io(&p))?;
                report.manifests_removed += 1;
            }
        }
        for f in fsutil::walk_files(&self.inner.objects)? {
            let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if !referenced.contains(&name) {
                report.bytes_freed += fs::metadata(&f).map(|m| m.len()).unwrap_or(0);
                fs::remove_file(&f).map_err(CoreError::io(&f))?;
                report.objects_removed += 1;
            }
        }
        tracing::info!(?report, "backup gc");
        Ok(report)
    }

    // ---------- async wrappers ----------

    pub async fn capture_async(&self, paths: Vec<PathBuf>, reason: String, source: String) -> Result<Backup> {
        let s = self.clone();
        blocking(move || s.capture(&paths, &reason, &source)).await
    }

    pub async fn restore_async(&self, id: String, only: Option<Vec<PathBuf>>) -> Result<RestoreReport> {
        let s = self.clone();
        blocking(move || s.restore(&id, only.as_deref())).await
    }

    pub async fn verify_async(&self, id: String) -> Result<VerifyReport> {
        let s = self.clone();
        blocking(move || s.verify(&id)).await
    }

    pub async fn gc_async(&self, policy: GcPolicy) -> Result<GcReport> {
        let s = self.clone();
        blocking(move || s.gc(policy)).await
    }
}

/// `now_ms()`, but strictly increasing within the process so manifests always sort in capture order.
fn monotonic_ms() -> i64 {
    use std::sync::atomic::{AtomicI64, Ordering};
    static LAST: AtomicI64 = AtomicI64::new(0);
    let now = now_ms();
    let mut prev = LAST.load(Ordering::SeqCst);
    loop {
        let next = now.max(prev + 1);
        match LAST.compare_exchange(prev, next, Ordering::SeqCst, Ordering::SeqCst) {
            Ok(_) => return next,
            Err(p) => prev = p,
        }
    }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f).await.map_err(|e| CoreError::Other(format!("backup task: {e}")))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{ProcInfo, ProcessSource};

    fn tree_hashes(root: &Path) -> BTreeMap<PathBuf, String> {
        fsutil::walk_files(root)
            .unwrap()
            .into_iter()
            .map(|p| {
                let h = fsutil::hash_file(&p).unwrap().0;
                (p.strip_prefix(root).unwrap().to_path_buf(), h)
            })
            .collect()
    }

    fn setup() -> (tempfile::TempDir, BackupStore, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let store = BackupStore::open(&d.path().join("backups"), None, None).unwrap();
        let game = d.path().join("FiveM.app");
        fs::create_dir_all(game.join("citizen/common/data")).unwrap();
        fs::write(game.join("citizen/common/data/visualsettings.dat"), b"car.headlight.day.emissive.on 0.0\n").unwrap();
        fs::write(game.join("citizen/common/data/timecycle.xml"), b"<tc/>").unwrap();
        fs::write(game.join("CitizenFX.ini"), b"[Game]\n").unwrap();
        (d, store, game)
    }

    #[test]
    fn restore_returns_exact_hashes() {
        let (_d, store, game) = setup();
        let citizen = game.join("citizen");
        let ini = game.join("CitizenFX.ini");
        let new_file = game.join("plugins/new.asi");
        let before = tree_hashes(&game);

        let b = store.capture(&[citizen.clone(), ini.clone(), new_file.clone()], "test", "core").unwrap();
        assert_eq!(b.entries.iter().filter(|e| e.hash.is_none()).count(), 1, "missing file recorded as null");

        // Mutate: modify, delete, add inside a captured dir, create the "did not exist" file.
        fs::write(citizen.join("common/data/visualsettings.dat"), b"changed").unwrap();
        fs::remove_file(citizen.join("common/data/timecycle.xml")).unwrap();
        fs::write(citizen.join("common/data/extra.meta"), b"extra").unwrap();
        fs::write(&ini, b"[Game]\nIVPath=x\n").unwrap();
        fs::create_dir_all(new_file.parent().unwrap()).unwrap();
        fs::write(&new_file, b"asi").unwrap();
        let mutated = tree_hashes(&game);

        let r = store.restore(&b.id, None).unwrap();
        assert_eq!(r.written, 3, "{r:?}");
        assert_eq!(r.deleted, 2, "{r:?}");
        assert_eq!(tree_hashes(&game), before, "restore must bring back exactly the captured hashes");

        // Restore is itself undoable: the pre-restore backup brings the mutated state back.
        store.restore(&r.pre_restore_backup_id, None).unwrap();
        assert_eq!(tree_hashes(&game), mutated);
    }

    #[test]
    fn restore_only_subset_and_unchanged_skip() {
        let (_d, store, game) = setup();
        let vs = game.join("citizen/common/data/visualsettings.dat");
        let tc = game.join("citizen/common/data/timecycle.xml");
        let b = store.capture(&[game.join("citizen")], "t", "files").unwrap();
        fs::write(&vs, b"x").unwrap();
        fs::write(&tc, b"y").unwrap();
        let r = store.restore(&b.id, Some(std::slice::from_ref(&vs))).unwrap();
        assert_eq!((r.written, r.deleted), (1, 0));
        assert_eq!(fs::read(&tc).unwrap(), b"y", "out of scope file untouched");
        let r2 = store.restore(&b.id, Some(&[vs])).unwrap();
        assert_eq!((r2.written, r2.unchanged), (0, 1));
    }

    #[test]
    fn dedup_verify_and_corruption_detection() {
        let (d, store, game) = setup();
        let a = game.join("a.bin");
        let c = game.join("c.bin");
        fs::write(&a, b"same").unwrap();
        fs::write(&c, b"same").unwrap();
        let b1 = store.capture(&[a.clone(), c.clone()], "t", "core").unwrap();
        let b2 = store.capture(std::slice::from_ref(&a), "t", "core").unwrap();
        assert_eq!(b1.entries[0].hash, b2.entries[0].hash);
        let objects = fsutil::walk_files(&d.path().join("backups/objects")).unwrap();
        assert_eq!(objects.len(), 1, "identical content stored once");
        assert!(store.verify(&b1.id).unwrap().ok);

        fs::write(&objects[0], b"tampered").unwrap();
        let v = store.verify(&b1.id).unwrap();
        assert!(!v.ok && v.corrupt_objects.len() == 1);
        fs::write(&a, b"other").unwrap();
        assert_eq!(store.restore(&b1.id, None).unwrap_err().code(), "core.backup_corrupt");

        fs::remove_file(&objects[0]).unwrap();
        assert_eq!(store.verify(&b1.id).unwrap().missing_objects.len(), 1);
    }

    #[test]
    fn gc_keeps_recent_and_pinned_and_drops_orphans() {
        let (_d, store, game) = setup();
        let f = game.join("f.txt");
        let mut ids = Vec::new();
        for i in 0..5 {
            fs::write(&f, format!("v{i}")).unwrap();
            ids.push(store.capture(std::slice::from_ref(&f), "t", "core").unwrap().id);
        }
        store.pin(&ids[0], "mod:1").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(30));
        // keep_days = 0 → only "newest 2" and pinned survive.
        let r = store.gc(GcPolicy { keep_last: 2, keep_days: 0 }).unwrap();
        assert_eq!(r.manifests_removed, 2);
        assert_eq!(r.objects_removed, 2);
        let left: Vec<String> = store.list(None).unwrap().into_iter().map(|s| s.id).collect();
        assert!(left.contains(&ids[0]) && left.contains(&ids[3]) && left.contains(&ids[4]));
        for id in &left {
            assert!(store.verify(id).unwrap().ok);
        }
        store.unpin(&ids[0], "mod:1").unwrap();
        assert_eq!(store.gc(GcPolicy { keep_last: 2, keep_days: 0 }).unwrap().manifests_removed, 1);
        // Default policy keeps everything young.
        assert_eq!(store.gc(GcPolicy::default()).unwrap(), GcReport::default());
    }

    #[test]
    fn restore_refused_while_game_runs_and_event_published() {
        struct Src;
        impl ProcessSource for Src {
            fn snapshot(&mut self) -> Vec<ProcInfo> {
                vec![]
            }
        }
        let d = tempfile::tempdir().unwrap();
        let bus = EventBus::new();
        let mut rx = bus.subscribe();
        let game = GameWatcher::new(bus.clone());
        let store = BackupStore::open(&d.path().join("b"), Some(game.clone()), Some(bus)).unwrap();
        let f = d.path().join("x.txt");
        fs::write(&f, b"1").unwrap();
        let b = store.capture(std::slice::from_ref(&f), "why", "files").unwrap();
        match rx.try_recv().unwrap() {
            CoreEvent::BackupCreated { backup_id, reason, files } => {
                assert_eq!((backup_id, reason.as_str(), files), (b.id.clone(), "why", 1));
            }
            e => panic!("{e:?}"),
        }
        game.observe(&[ProcInfo { pid: 1, name: "FiveM.exe".into(), start_time: 0, exe: None }], &mut Src);
        assert_eq!(store.restore(&b.id, None).unwrap_err().code(), "core.game_running");
        assert!(store.get("../etc").is_err());
    }
}
