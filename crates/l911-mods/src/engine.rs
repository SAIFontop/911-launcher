//! Reconcile engine: puts targets on disk into the state "base + enabled mods in load order".
//!
//! Install, uninstall, toggle, load order, conflict picks, profiles and PLAY's session disabling are
//! all the same operation — change the database, then [`Engine::apply`] the affected targets — so
//! the files on disk never drift from what the database says.
//!
//! A transaction ([`Engine::transact`]) is SYSTEM.md 2.3 steps 7–9: `BackupStore::capture` of every
//! physical file → journal entry (restore that backup) → writes in order → verification. Any error
//! restores the backup (byte-identical) and the caller rolls the database back.
//!
//! Base state ("what was there before the first mod") is recorded once per target in `bases`:
//! - `file:` targets — `existed` + content copy in `<data>\bases\<hash>`;
//! - `arc:<archive>` — whether we created the `mods\` archive (copy of the game's) or it existed;
//! - `fbase:<file>` — the native data file a `val:` target lives in: `existed`, the base text (`hash`,
//!   the game's copy when the file did not exist) and, in `value`, the hash we last wrote.

use crate::archive::Archives;
use crate::db::{Base, Db, FileRow};
use crate::error::{ModsError, Result};
use crate::layout::{join_rel, Layout, Target};
use crate::model::{ModId, TargetKind};
use l911_core::Core;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// How the backup + journal of a change is taken.
pub enum Guard<'a> {
    /// Own backup + `manual` journal entry, completed on success.
    Own { reason: String },
    /// The caller already captured the files (PLAY: `PreflightCtx::temp_change_files`).
    External(&'a [PathBuf]),
}

#[derive(Debug, Clone, Default)]
pub struct TxReport {
    pub backup_id: Option<String>,
    pub ops: usize,
}

/// Test hook: fail after this many write operations (`usize::MAX` = never).
#[derive(Debug)]
pub struct Fault(pub AtomicUsize);

impl Default for Fault {
    fn default() -> Self {
        Fault(AtomicUsize::new(usize::MAX))
    }
}

pub struct Engine<'a> {
    pub core: &'a Arc<Core>,
    pub layout: &'a Layout,
    pub archives: &'a dyn Archives,
    pub db: &'a Mutex<Db>,
    pub fault: &'a Fault,
}

/// Snapshot of what decides a target's state.
struct World {
    rows: HashMap<String, Vec<FileRow>>,
    order: HashMap<ModId, i64>,
    enabled: HashSet<ModId>,
    picks: HashMap<String, ModId>,
}

impl World {
    fn winner(&self, target: &str, excluded: &HashSet<ModId>) -> Option<&FileRow> {
        let rows = self.rows.get(target)?;
        let live: Vec<&FileRow> = rows.iter().filter(|r| self.enabled.contains(&r.mod_id) && !excluded.contains(&r.mod_id)).collect();
        if let Some(p) = self.picks.get(target) {
            if let Some(r) = live.iter().find(|r| &r.mod_id == p) {
                return Some(r);
            }
        }
        live.into_iter().max_by_key(|r| self.order.get(&r.mod_id).copied().unwrap_or(0))
    }
}

pub fn blob_path(layout: &Layout, mod_id: &str, hash: &str) -> PathBuf {
    layout.store().join(mod_id).join(hash)
}

fn lock(db: &Mutex<Db>) -> std::sync::MutexGuard<'_, Db> {
    db.lock().unwrap_or_else(|e| e.into_inner())
}

fn hash_of(p: &Path) -> Result<Option<String>> {
    if !p.is_file() {
        return Ok(None);
    }
    Ok(Some(l911_core::fsutil::hash_file(p)?.0))
}

/// Copies `src` over `dst` atomically (temp + rename) unless the content is already equal.
fn put_file(src: &Path, dst: &Path, expected: Option<&str>) -> Result<bool> {
    if let (Some(h), Ok(Some(cur))) = (expected, hash_of(dst)) {
        if cur == h {
            return Ok(false);
        }
    }
    if let Some(d) = dst.parent() {
        std::fs::create_dir_all(d).map_err(ModsError::io(d))?;
    }
    let tmp = l911_core::fsutil::temp_sibling(dst);
    std::fs::copy(src, &tmp).map_err(ModsError::io(src))?;
    l911_core::fsutil::replace_file(&tmp, dst)?;
    Ok(true)
}

/// Removes `p` and then its parents while empty, never above `stop` or its direct children.
fn remove_file_and_empty_parents(p: &Path, stop: &Path) -> Result<()> {
    match std::fs::remove_file(p) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(ModsError::io(p)(e)),
    }
    let mut d = p.parent();
    while let Some(dir) = d {
        if !crate::layout::is_under(dir, stop) || dir.parent().is_none_or(|pp| !crate::layout::is_under(pp, stop) || pp == stop) {
            break;
        }
        if std::fs::remove_dir(dir).is_err() {
            break;
        }
        d = dir.parent();
    }
    Ok(())
}

// ------------------------------------------------------------------ value files

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValFmt {
    Vs,
    Gta5Settings,
    Xml,
}

pub fn val_fmt(scoped_file: &str) -> ValFmt {
    if scoped_file.ends_with("visualsettings.dat") {
        ValFmt::Vs
    } else if scoped_file == "cfx/gta5_settings.xml" {
        ValFmt::Gta5Settings
    } else {
        ValFmt::Xml
    }
}

/// Short keys → XPath: timecycle `REGION/param`, weather `WEATHER/Param`, weapons `WEAPON/Stat`.
/// A key starting with `/` is already an XPath.
pub fn expand_key(scoped_file: &str, key: &str) -> String {
    if key.starts_with('/') {
        return key.to_string();
    }
    let (a, b) = key.split_once('/').unwrap_or(("GLOBAL", key));
    if scoped_file.contains("/timecycle/") {
        format!("/timecycle_keyframe_data/cycle/region[@name='{a}']/{b}/text()")
    } else if scoped_file.ends_with("weather.xml") {
        format!("/CContentsOfWeatherXmlFile/WeatherTypes/Item[Name='{a}']/{b}/@value")
    } else {
        format!("//Item[Name='{a}']/{b}/@value")
    }
}

pub fn get_value(fmt: ValFmt, scoped_file: &str, text: &str, key: &str) -> Result<Option<String>> {
    Ok(match fmt {
        ValFmt::Vs => l911_files::visual::parse_vs(text).into_iter().find(|e| e.key.eq_ignore_ascii_case(key)).map(|e| e.value),
        ValFmt::Gta5Settings => l911_files::visual::parse_xml_settings(text)?.into_iter().find(|e| e.key.eq_ignore_ascii_case(key)).map(|e| e.value),
        ValFmt::Xml => crate::xmledit::Doc::parse(text)?.get(&expand_key(scoped_file, key))?,
    })
}

pub fn set_values(fmt: ValFmt, scoped_file: &str, text: &str, changes: &[(String, String)]) -> Result<String> {
    if changes.is_empty() {
        return Ok(text.to_string());
    }
    Ok(match fmt {
        ValFmt::Vs => {
            let ch: Vec<l911_files::visual::VisualChange> = changes.iter().map(|(k, v)| l911_files::visual::VisualChange { key: k.clone(), value: v.clone() }).collect();
            l911_files::visual::apply_vs(text, &ch)?
        }
        ValFmt::Gta5Settings => {
            let ch: Vec<l911_files::visual::VisualChange> = changes.iter().map(|(k, v)| l911_files::visual::VisualChange { key: k.clone(), value: v.clone() }).collect();
            l911_files::visual::apply_xml_settings(text, &ch, &l911_files::schema::Schemas::embedded())?
        }
        ValFmt::Xml => {
            let ch: Vec<(String, String)> = changes.iter().map(|(k, v)| (expand_key(scoped_file, k), v.clone())).collect();
            crate::xmledit::set_values(text, &ch)?
        }
    })
}

/// Numbers compare as numbers (`1.0` == `1.000000`), the rest as trimmed text.
pub fn same_value(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim(), b.trim());
    if a == b {
        return true;
    }
    let na: Vec<Option<f64>> = a.split_whitespace().map(|t| t.parse().ok()).collect();
    let nb: Vec<Option<f64>> = b.split_whitespace().map(|t| t.parse().ok()).collect();
    na.len() == nb.len() && na.iter().zip(&nb).all(|(x, y)| matches!((x, y), (Some(x), Some(y)) if (x - y).abs() <= 1e-6 * x.abs().max(1.0)))
}

impl<'a> Engine<'a> {
    fn tick(&self, ops: &mut usize) -> Result<()> {
        *ops += 1;
        if *ops > self.fault.0.load(Ordering::SeqCst) {
            return Err(ModsError::Injected(format!("after {} operation(s)", *ops - 1)));
        }
        Ok(())
    }

    fn world(&self, targets: &BTreeSet<String>) -> Result<World> {
        let db = lock(self.db);
        let mut rows: HashMap<String, Vec<FileRow>> = HashMap::new();
        for t in targets {
            rows.insert(t.clone(), db.files_for(t)?);
        }
        let mods = db.mods()?;
        Ok(World {
            rows,
            order: mods.iter().map(|m| (m.id.clone(), m.load_order)).collect(),
            enabled: mods.iter().filter(|m| m.enabled).map(|m| m.id.clone()).collect(),
            picks: db.picks()?.into_iter().collect(),
        })
    }

    /// Read-only: every enabled mod whose effect is not on disk as the engine left it.
    /// Returns `(mod_id, target, reason)`; reasons: `missing` (file or archive gone),
    /// `changed` (different content or value), `payload_missing` (the mod's stored copy is gone).
    /// Archive entries are checked at archive level (the `mods\` copy exists), not entry by entry.
    pub fn check(&self, excluded: &HashSet<ModId>) -> Result<Vec<(ModId, String, &'static str)>> {
        let targets: BTreeSet<String> = lock(self.db).all_files()?.into_iter().map(|r| r.target).collect();
        let w = self.world(&targets)?;
        let mut out = Vec::new();
        let mut texts: HashMap<String, Option<String>> = HashMap::new();
        for t in &targets {
            for r in w.rows.get(t).into_iter().flatten() {
                if w.enabled.contains(&r.mod_id) && !excluded.contains(&r.mod_id) && r.op == "put" {
                    if let Some(h) = &r.hash {
                        if !blob_path(self.layout, &r.mod_id, h).is_file() {
                            out.push((r.mod_id.clone(), t.clone(), "payload_missing"));
                        }
                    }
                }
            }
            let Some(win) = w.winner(t, excluded) else { continue };
            let p = Target::parse(t)?;
            let path = self.layout.physical(t)?;
            let bad = match p.kind {
                TargetKind::File => {
                    let now = hash_of(&path)?;
                    match (win.op.as_str(), now) {
                        ("delete", None) => None,
                        ("delete", Some(_)) => Some("changed"),
                        (_, None) => Some("missing"),
                        (_, Some(h)) => (Some(&h) != win.hash.as_ref()).then_some("changed"),
                    }
                }
                TargetKind::RpfEntry => (!path.is_file()).then_some("missing"),
                TargetKind::XmlValue => {
                    let text = texts.entry(p.file.clone()).or_insert_with(|| std::fs::read_to_string(&path).ok());
                    match (text.as_deref(), win.value.as_deref()) {
                        (None, _) => Some("missing"),
                        (Some(text), Some(v)) => {
                            let got = get_value(val_fmt(&p.file), &p.file, text, &p.key)?;
                            (!got.as_deref().is_some_and(|g| same_value(g, v))).then_some("changed")
                        }
                        (Some(_), None) => None,
                    }
                }
            };
            if let Some(reason) = bad {
                out.push((win.mod_id.clone(), t.clone(), reason));
            }
        }
        Ok(out)
    }

    /// Expands `targets` with every target sharing a physical file with them (an archive's other
    /// entries, a value file's other keys): those decide whether the file goes back to its base.
    pub fn expand(&self, targets: &BTreeSet<String>) -> Result<BTreeSet<String>> {
        let db = lock(self.db);
        let mut out = targets.clone();
        for t in targets {
            let p = Target::parse(t)?;
            match p.kind {
                TargetKind::RpfEntry => out.extend(db.targets_like(&format!("rpf:{}|", p.file))?),
                TargetKind::XmlValue => out.extend(db.targets_like(&format!("val:{}|", p.file))?),
                TargetKind::File => {}
            }
        }
        Ok(out)
    }

    /// Files a change to `targets` writes (what to back up).
    pub fn physical(&self, targets: &BTreeSet<String>) -> Result<Vec<PathBuf>> {
        let mut set = BTreeSet::new();
        for t in targets {
            set.insert(self.layout.physical(t)?);
        }
        Ok(set.into_iter().collect())
    }

    /// Steps 7–9 around [`Engine::apply`].
    pub async fn transact(&self, targets: &BTreeSet<String>, excluded: &HashSet<ModId>, guard: Guard<'_>) -> Result<TxReport> {
        let targets = self.expand(targets)?;
        if targets.is_empty() {
            return Ok(TxReport::default());
        }
        self.core.ensure_can_write()?;
        // Bases are read before anything is written (nothing on disk changes here).
        self.record_bases(&targets).await?;
        let phys = self.physical(&targets)?;
        let (backup_id, journal_id) = match &guard {
            Guard::Own { reason } => {
                let b = self.core.backups.capture_async(phys.clone(), reason.clone(), "mods".into()).await?;
                let j = self.core.journal.record_backup_restore(l911_core::journal::SCOPE_MANUAL, None, reason, &b.id, None)?;
                (Some(b.id), Some(j))
            }
            Guard::External(_) => (None, None),
        };
        match self.apply(&targets, excluded).await {
            Ok(ops) => {
                self.prune_dirs(&phys)?;
                if let Some(j) = journal_id {
                    self.core.journal.complete(&j)?;
                }
                Ok(TxReport { backup_id, ops })
            }
            Err(e) => {
                tracing::warn!(%e, "mods change failed; restoring the backup");
                if let Some(b) = &backup_id {
                    if let Err(re) = self.core.backups.restore_async(b.clone(), None).await {
                        tracing::error!(%re, "restore after a failed mods change failed; the journal keeps the entry for the next start");
                        return Err(ModsError::RolledBack(format!("{e}; restore failed: {re}")));
                    }
                }
                if let Err(pe) = self.prune_dirs(&phys) {
                    tracing::warn!(%pe, "mods: empty folder cleanup after a rollback failed");
                }
                if let Some(j) = journal_id {
                    let _ = self.core.journal.complete(&j);
                }
                Err(e)
            }
        }
    }

    /// Writes + verifies `targets` (already expanded). Returns the number of write operations.
    pub async fn apply(&self, targets: &BTreeSet<String>, excluded: &HashSet<ModId>) -> Result<usize> {
        let world = self.world(targets)?;
        let mut files = Vec::new();
        let mut archives: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut values: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for t in targets {
            let p = Target::parse(t)?;
            match p.kind {
                TargetKind::File => files.push(t.clone()),
                TargetKind::RpfEntry => archives.entry(p.file).or_default().push(t.clone()),
                TargetKind::XmlValue => values.entry(p.file).or_default().push(t.clone()),
            }
        }
        let mut ops = 0usize;
        for t in &files {
            self.apply_file(t, &world, excluded, &mut ops)?;
        }
        for (a, ts) in &archives {
            self.apply_archive(a, ts, &world, excluded, &mut ops).await?;
        }
        for (f, ts) in &values {
            self.apply_values(f, ts, &world, excluded, &mut ops).await?;
        }
        self.cleanup(targets)?;
        Ok(ops)
    }

    // ---------------------------------------------------------------- bases

    /// Records the base of every target that has none yet (call before any write).
    pub async fn record_bases(&self, targets: &BTreeSet<String>) -> Result<()> {
        self.record_dirs(&self.physical(targets)?)?;
        for t in targets {
            let p = Target::parse(t)?;
            match p.kind {
                TargetKind::File => {
                    if lock(self.db).base(t)?.is_none() {
                        let path = self.layout.physical(t)?;
                        let b = self.snapshot_base(&path)?;
                        lock(self.db).set_base(t, &b)?;
                    }
                }
                TargetKind::RpfEntry => {
                    let key = format!("arc:{}", p.file);
                    if lock(self.db).base(&key)?.is_none() {
                        let path = join_rel(&self.layout.app, &p.file)?;
                        let b = if path.is_file() { self.snapshot_base(&path)? } else { Base { existed: false, hash: None, value: None } };
                        if !b.existed && self.layout.game_archive(&p.file).is_none() {
                            return Err(ModsError::NotFound(format!("game archive for {}", p.file)));
                        }
                        let db = lock(self.db);
                        db.set_base(&key, &b)?;
                        db.set_archive(&p.file, !b.existed)?;
                        drop(db);
                    }
                }
                TargetKind::XmlValue => {
                    let key = format!("fbase:{}", p.file);
                    if lock(self.db).base(&key)?.is_none() {
                        let path = self.layout.scoped(&p.file)?;
                        let b = if path.is_file() {
                            self.snapshot_base(&path)?
                        } else {
                            let hash = self.game_copy(&p.file).await?;
                            Base { existed: false, hash: Some(hash), value: None }
                        };
                        lock(self.db).set_base(&key, &b)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn snapshot_base(&self, path: &Path) -> Result<Base> {
        if !path.is_file() {
            return Ok(Base { existed: false, hash: None, value: None });
        }
        let dir = self.layout.bases();
        std::fs::create_dir_all(&dir).map_err(ModsError::io(&dir))?;
        let tmp = dir.join(format!("tmp-{}", uuid::Uuid::new_v4().simple()));
        let (hash, _) = l911_core::fsutil::copy_hashing(path, &tmp)?;
        let dst = dir.join(&hash);
        if dst.is_file() {
            let _ = std::fs::remove_file(&tmp);
        } else {
            std::fs::rename(&tmp, &dst).map_err(ModsError::io(&dst))?;
        }
        Ok(Base { existed: true, hash: Some(hash), value: None })
    }

    /// The game's copy of a `citizen\common\…` data file, stored in `bases\`. Returns its hash.
    pub async fn game_copy(&self, scoped_file: &str) -> Result<String> {
        let rest = scoped_file
            .strip_prefix("app/citizen/")
            .ok_or_else(|| ModsError::NotFound(format!("{scoped_file} has no game copy (start FiveM once to create it)")))?;
        let gta = self.layout.gta.clone().ok_or_else(|| ModsError::NotFound("GTA V folder".into()))?;
        let dir = self.layout.bases();
        std::fs::create_dir_all(&dir).map_err(ModsError::io(&dir))?;
        let tmp = dir.join(format!("tmp-{}", uuid::Uuid::new_v4().simple()));
        let mut found = false;
        for (arc, entry) in [("update/update.rpf", rest.to_string()), ("common.rpf", rest.strip_prefix("common/").unwrap_or(rest).to_string())] {
            let a = join_rel(&gta, arc)?;
            if a.is_file() && self.archives.extract(&a, &entry, &tmp).await? {
                found = true;
                break;
            }
        }
        if !found {
            return Err(ModsError::NotFound(format!("{rest} is not in the game archives")));
        }
        let (hash, _) = l911_core::fsutil::hash_file(&tmp)?;
        let dst = dir.join(&hash);
        if dst.is_file() {
            let _ = std::fs::remove_file(&tmp);
        } else {
            std::fs::rename(&tmp, &dst).map_err(ModsError::io(&dst))?;
        }
        Ok(hash)
    }

    /// Text the values of `scoped_file` start from: the file on disk, else its base text.
    pub async fn value_text(&self, scoped_file: &str) -> Result<(String, Option<Base>)> {
        let path = self.layout.scoped(scoped_file)?;
        let base = lock(self.db).base(&format!("fbase:{scoped_file}"))?;
        if path.is_file() {
            let b = std::fs::read(&path).map_err(ModsError::io(&path))?;
            return Ok((String::from_utf8(b).map_err(|_| ModsError::Invalid(format!("{scoped_file} is not UTF-8")))?, base));
        }
        let hash = match base.as_ref().and_then(|b| b.hash.clone()) {
            Some(h) => h,
            None => self.game_copy(scoped_file).await?,
        };
        Ok((self.base_text(&hash)?, base))
    }

    pub fn base_text(&self, hash: &str) -> Result<String> {
        let p = self.layout.bases().join(hash);
        let b = std::fs::read(&p).map_err(ModsError::io(&p))?;
        String::from_utf8(b).map_err(|_| ModsError::Invalid("base file is not UTF-8".into()))
    }

    // ---------------------------------------------------------------- file targets

    fn apply_file(&self, t: &str, w: &World, ex: &HashSet<ModId>, ops: &mut usize) -> Result<()> {
        let path = self.layout.physical(t)?;
        let root = if t.starts_with("file:cfx/") { &self.layout.cfx } else { &self.layout.app };
        let base = lock(self.db).base(t)?.unwrap_or(Base { existed: false, hash: None, value: None });
        let expected: Option<String> = match w.winner(t, ex) {
            Some(r) if r.op == "delete" => {
                if path.exists() {
                    self.tick(ops)?;
                    remove_file_and_empty_parents(&path, root)?;
                }
                None
            }
            Some(r) => {
                let h = r.hash.clone().ok_or_else(|| ModsError::Invalid(format!("{t}: put without content")))?;
                if put_file(&blob_path(self.layout, &r.mod_id, &h), &path, Some(&h))? {
                    self.tick(ops)?;
                }
                Some(h)
            }
            None => match (base.existed, base.hash.clone()) {
                (true, Some(h)) => {
                    if put_file(&self.layout.bases().join(&h), &path, Some(&h))? {
                        self.tick(ops)?;
                    }
                    Some(h)
                }
                _ => {
                    if path.exists() {
                        self.tick(ops)?;
                        remove_file_and_empty_parents(&path, root)?;
                    }
                    None
                }
            },
        };
        // Step 9: verify.
        let now = hash_of(&path)?;
        if now != expected {
            return Err(ModsError::Verify(format!("{}: expected {expected:?}, found {now:?}", path.display())));
        }
        Ok(())
    }

    // ---------------------------------------------------------------- archive entries

    async fn apply_archive(&self, archive: &str, ts: &[String], w: &World, ex: &HashSet<ModId>, ops: &mut usize) -> Result<()> {
        let path = join_rel(&self.layout.app, archive)?;
        let base = lock(self.db).base(&format!("arc:{archive}"))?.unwrap_or(Base { existed: path.is_file(), hash: None, value: None });
        let any_winner = ts.iter().any(|t| w.winner(t, ex).is_some());
        if !any_winner {
            // Nothing of ours left in this archive: back to exactly what it was.
            match (base.existed, &base.hash) {
                (true, Some(h)) => {
                    if put_file(&self.layout.bases().join(h), &path, Some(h))? {
                        self.tick(ops)?;
                    }
                }
                _ => {
                    if path.exists() {
                        self.tick(ops)?;
                        remove_file_and_empty_parents(&path, &self.layout.app)?;
                    }
                }
            }
            return Ok(());
        }
        let source = self.archive_source(archive, &base)?;
        if !path.is_file() {
            self.tick(ops)?;
            if let Some(d) = path.parent() {
                std::fs::create_dir_all(d).map_err(ModsError::io(d))?;
            }
            let tmp = l911_core::fsutil::temp_sibling(&path);
            std::fs::copy(&source, &tmp).map_err(ModsError::io(&source))?;
            l911_core::fsutil::replace_file(&tmp, &path)?;
        }
        let work = self.layout.work();
        std::fs::create_dir_all(&work).map_err(ModsError::io(&work))?;
        let mut expect: Vec<(String, Option<String>)> = Vec::new();
        for t in ts {
            let entry = Target::parse(t)?.key;
            match w.winner(t, ex) {
                Some(r) if r.op == "delete" => {
                    self.tick(ops)?;
                    self.archives.delete(&path, &entry).await?;
                    expect.push((entry, None));
                }
                Some(r) => {
                    let h = r.hash.clone().ok_or_else(|| ModsError::Invalid(format!("{t}: put without content")))?;
                    self.tick(ops)?;
                    self.archives.put(&path, &entry, &blob_path(self.layout, &r.mod_id, &h)).await?;
                    expect.push((entry, Some(h)));
                }
                None => {
                    let tmp = work.join(format!("base-{}", uuid::Uuid::new_v4().simple()));
                    self.tick(ops)?;
                    if self.archives.extract(&source, &entry, &tmp).await? {
                        self.archives.put(&path, &entry, &tmp).await?;
                        let h = l911_core::fsutil::hash_file(&tmp)?.0;
                        let _ = std::fs::remove_file(&tmp);
                        expect.push((entry, Some(h)));
                    } else {
                        self.archives.delete(&path, &entry).await?;
                        expect.push((entry, None));
                    }
                }
            }
        }
        // Step 9: every entry reads back as expected; the archive is structurally sound.
        for (entry, h) in expect {
            let tmp = work.join(format!("verify-{}", uuid::Uuid::new_v4().simple()));
            let found = self.archives.extract(&path, &entry, &tmp).await?;
            let got = if found { Some(l911_core::fsutil::hash_file(&tmp)?.0) } else { None };
            let _ = std::fs::remove_file(&tmp);
            if got != h {
                return Err(ModsError::Verify(format!("{archive} › {entry}: expected {h:?}, found {got:?}")));
            }
        }
        let problems = self.archives.validate(&path).await?;
        if !problems.is_empty() {
            return Err(ModsError::Verify(format!("{archive}: {}", problems.join("; "))));
        }
        Ok(())
    }

    fn archive_source(&self, archive: &str, base: &Base) -> Result<PathBuf> {
        match (base.existed, &base.hash) {
            (true, Some(h)) => Ok(self.layout.bases().join(h)),
            _ => self.layout.game_archive(archive).ok_or_else(|| ModsError::NotFound(format!("game archive for {archive}"))),
        }
    }

    // ---------------------------------------------------------------- values

    async fn apply_values(&self, file: &str, ts: &[String], w: &World, ex: &HashSet<ModId>, ops: &mut usize) -> Result<()> {
        let fmt = val_fmt(file);
        let path = self.layout.scoped(file)?;
        let root = if file.starts_with("cfx/") { self.layout.cfx.clone() } else { self.layout.app.clone() };
        let (text, base) = self.value_text(file).await?;
        let base = base.ok_or_else(|| ModsError::Invalid(format!("{file}: no base recorded")))?;
        let base_hash = base.hash.clone().ok_or_else(|| ModsError::Invalid(format!("{file}: base without content")))?;
        let any_winner = ts.iter().any(|t| w.winner(t, ex).is_some());
        let current_hash = hash_of(&path)?;
        let untouched_since_us = current_hash.is_some() && current_hash == base.value;

        if !any_winner && (untouched_since_us || !path.is_file()) {
            // Exactly back to the base: same bytes (or absent again).
            if base.existed {
                if put_file(&self.layout.bases().join(&base_hash), &path, Some(&base_hash))? {
                    self.tick(ops)?;
                }
            } else if path.exists() {
                self.tick(ops)?;
                remove_file_and_empty_parents(&path, &root)?;
            }
            lock(self.db).update_base_value(&format!("fbase:{file}"), None)?;
            return Ok(());
        }
        // Per value: winner, or the base value (keeps edits made to other keys since).
        let base_text = self.base_text(&base_hash)?;
        let mut changes: Vec<(String, String)> = Vec::new();
        for t in ts {
            let key = Target::parse(t)?.key;
            let v = match w.winner(t, ex) {
                Some(r) => r.value.clone().ok_or_else(|| ModsError::Invalid(format!("{t}: set without value")))?,
                None => match get_value(fmt, file, &base_text, &key)? {
                    Some(v) => v,
                    None => continue,
                },
            };
            changes.push((key, v));
        }
        let out = set_values(fmt, file, &text, &changes)?;
        if !path.is_file() || out != text {
            self.tick(ops)?;
            if let Some(d) = path.parent() {
                std::fs::create_dir_all(d).map_err(ModsError::io(d))?;
            }
            l911_core::fsutil::write_atomic(&path, out.as_bytes())?;
        }
        // Step 9.
        let check = std::fs::read_to_string(&path).map_err(ModsError::io(&path))?;
        for (k, v) in &changes {
            let got = get_value(fmt, file, &check, k)?;
            if !got.as_deref().is_some_and(|g| same_value(g, v)) {
                return Err(ModsError::Verify(format!("{file} › {k}: expected {v}, found {got:?}")));
            }
        }
        let h = hash_of(&path)?;
        lock(self.db).update_base_value(&format!("fbase:{file}"), h.as_deref())?;
        Ok(())
    }

    /// Forgets bases of targets no mod references any more (they are back to base now).
    /// Folders between a root (`FiveM.app`, `CitizenFX`) and `p`, deepest first, with their base key.
    fn dirs_of(&self, p: &Path) -> Vec<(PathBuf, String)> {
        let mut out = Vec::new();
        for (tag, root) in [("app", &self.layout.app), ("cfx", &self.layout.cfx)] {
            if !crate::layout::is_under(p, root) {
                continue;
            }
            let mut d = p.parent();
            while let Some(dir) = d {
                if dir == root.as_path() || !crate::layout::is_under(dir, root) {
                    break;
                }
                let rel = dir.strip_prefix(root).map(|r| r.to_string_lossy().replace('\\', "/").to_ascii_lowercase()).unwrap_or_default();
                out.push((dir.to_path_buf(), format!("dir:{tag}/{rel}")));
                d = dir.parent();
            }
            break;
        }
        out
    }

    /// Remembers, once, whether each folder a change may create existed before mods touched it.
    fn record_dirs(&self, phys: &[PathBuf]) -> Result<()> {
        let db = lock(self.db);
        for p in phys {
            for (dir, key) in self.dirs_of(p) {
                if db.base(&key)?.is_none() {
                    db.set_base(&key, &Base { existed: dir.is_dir(), hash: None, value: None })?;
                }
            }
        }
        Ok(())
    }

    /// Removes the folders mods created that are empty again (after a removal or a rollback).
    pub fn prune_dirs(&self, phys: &[PathBuf]) -> Result<()> {
        let db = lock(self.db);
        let mut all: Vec<(PathBuf, String)> = phys.iter().flat_map(|p| self.dirs_of(p)).collect();
        all.sort_by_key(|(d, _)| std::cmp::Reverse(d.components().count()));
        all.dedup_by(|a, b| a.1 == b.1);
        for (dir, key) in all {
            let Some(b) = db.base(&key)? else { continue };
            if b.existed {
                continue;
            }
            let empty = std::fs::read_dir(&dir).map(|mut r| r.next().is_none()).unwrap_or(false);
            if empty {
                std::fs::remove_dir(&dir).map_err(ModsError::io(&dir))?;
            }
            if !dir.exists() {
                db.delete_base(&key)?;
            }
        }
        Ok(())
    }

    fn cleanup(&self, targets: &BTreeSet<String>) -> Result<()> {
        let db = lock(self.db);
        let mut archives = BTreeSet::new();
        let mut files = BTreeSet::new();
        for t in targets {
            if !db.files_for(t)?.is_empty() {
                continue;
            }
            let p = Target::parse(t)?;
            match p.kind {
                TargetKind::File => db.delete_base(t)?,
                TargetKind::RpfEntry => {
                    archives.insert(p.file);
                }
                TargetKind::XmlValue => {
                    files.insert(p.file);
                }
            }
        }
        for a in archives {
            if db.targets_like(&format!("rpf:{a}|"))?.is_empty() {
                db.delete_base(&format!("arc:{a}"))?;
                db.delete_archive(&a)?;
            }
        }
        for f in files {
            if db.targets_like(&format!("val:{f}|"))?.is_empty() {
                db.delete_base(&format!("fbase:{f}"))?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_expand_by_file() {
        assert_eq!(
            expand_key("app/citizen/common/data/timecycle/w_clear.xml", "GLOBAL/sky_stars_iten"),
            "/timecycle_keyframe_data/cycle/region[@name='GLOBAL']/sky_stars_iten/text()"
        );
        assert_eq!(expand_key("app/citizen/common/data/levels/gta5/weather.xml", "RAIN/Rain"), "/CContentsOfWeatherXmlFile/WeatherTypes/Item[Name='RAIN']/Rain/@value");
        assert_eq!(expand_key("app/citizen/common/data/ai/weapons.meta", "WEAPON_PISTOL/Damage"), "//Item[Name='WEAPON_PISTOL']/Damage/@value");
        assert!(same_value("1.0 2", "1.000000 2.0") && !same_value("1", "1.1"));
    }
}
