//! Recovery journal (SYSTEM.md 1.5).
//!
//! Every **temporary** change (a mod moved aside for one session, a session tweak, a power plan…)
//! is written to `state/journal.json` **before** it happens. An entry is removed when the change
//! is reverted (or made permanent with [`Journal::complete`]).
//! If the launcher dies, the next start calls [`Journal::revert_all`] after every plugin has
//! registered its undo handlers, which puts everything back.
//!
//! Undo is dispatched by `kind` to a registered [`UndoHandler`]. Core ships one handler,
//! [`BACKUP_RESTORE`] (`{ "backup_id": "...", "only": [paths]? }` → restore that backup), which
//! covers any file change taken with a backup first.

use crate::backup::BackupStore;
use crate::error::{CoreError, ErrorPayload, Result};
use crate::fsutil::{self, now_ms};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

/// Built-in undo kind: restore a backup.
pub const BACKUP_RESTORE: &str = "core.backup_restore";
/// Scope used for changes not tied to a join session.
pub const SCOPE_MANUAL: &str = "manual";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct JournalEntry {
    pub id: String,
    /// Usually the preflight session id; [`SCOPE_MANUAL`] otherwise.
    pub scope: String,
    /// Preflight step that made the change, if any.
    pub step: Option<String>,
    /// Undo handler key, e.g. `core.backup_restore`, `perf.power_plan`.
    pub kind: String,
    pub description: String,
    pub payload: serde_json::Value,
    pub created_at: i64,
    #[serde(default)]
    pub attempts: u32,
    #[serde(default)]
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct JournalFailure {
    pub id: String,
    pub kind: String,
    pub error: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct RevertReport {
    pub reverted: u32,
    pub failed: Vec<JournalFailure>,
}

/// Puts one kind of temporary change back.
#[async_trait]
pub trait UndoHandler: Send + Sync {
    async fn undo(&self, entry: &JournalEntry) -> std::result::Result<(), ErrorPayload>;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BackupRestorePayload {
    backup_id: String,
    #[serde(default)]
    only: Option<Vec<PathBuf>>,
}

struct BackupRestoreUndo(BackupStore);

#[async_trait]
impl UndoHandler for BackupRestoreUndo {
    async fn undo(&self, entry: &JournalEntry) -> std::result::Result<(), ErrorPayload> {
        let p: BackupRestorePayload = serde_json::from_value(entry.payload.clone()).map_err(CoreError::from)?;
        self.0.restore_async(p.backup_id, p.only).await?;
        Ok(())
    }
}

pub struct Journal {
    file: PathBuf,
    entries: Mutex<Vec<JournalEntry>>,
    handlers: RwLock<HashMap<String, Arc<dyn UndoHandler>>>,
    revert_lock: tokio::sync::Mutex<()>,
}

impl Journal {
    /// Loads `file` (entries left by a crash stay pending until reverted).
    /// A corrupt file is moved aside (`journal.json.corrupt-<ms>`) and an empty journal is used.
    pub fn open(file: &Path) -> Result<Journal> {
        let entries = match std::fs::read(file) {
            Ok(bytes) => match serde_json::from_slice::<Vec<JournalEntry>>(&bytes) {
                Ok(v) => v,
                Err(e) => {
                    let aside = file.with_extension(format!("json.corrupt-{}", now_ms()));
                    tracing::error!(%e, aside = %aside.display(), "journal unreadable, moved aside");
                    let _ = std::fs::rename(file, &aside);
                    Vec::new()
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(CoreError::io(file)(e)),
        };
        if !entries.is_empty() {
            tracing::warn!(pending = entries.len(), "journal has entries from a previous run");
        }
        Ok(Journal {
            file: file.to_path_buf(),
            entries: Mutex::new(entries),
            handlers: RwLock::new(HashMap::new()),
            revert_lock: tokio::sync::Mutex::new(()),
        })
    }

    /// Registers the built-in `core.backup_restore` handler.
    pub fn register_backup_undo(&self, store: BackupStore) {
        self.register_undo(BACKUP_RESTORE, Arc::new(BackupRestoreUndo(store)));
    }

    /// Registers (or replaces) the handler for `kind`. Sections do this in their plugin `setup`.
    pub fn register_undo(&self, kind: &str, handler: Arc<dyn UndoHandler>) {
        self.handlers.write().expect("journal handlers").insert(kind.to_string(), handler);
    }

    fn persist(&self, entries: &[JournalEntry]) -> Result<()> {
        fsutil::write_json_atomic(&self.file, &entries)
    }

    /// Writes the entry durably and returns its id. Call **before** making the change.
    pub fn record(
        &self,
        scope: &str,
        step: Option<&str>,
        kind: &str,
        description: &str,
        payload: serde_json::Value,
    ) -> Result<String> {
        let entry = JournalEntry {
            id: uuid::Uuid::new_v4().simple().to_string(),
            scope: scope.to_string(),
            step: step.map(str::to_string),
            kind: kind.to_string(),
            description: description.to_string(),
            payload,
            created_at: now_ms(),
            attempts: 0,
            last_error: None,
        };
        let mut g = self.entries.lock().expect("journal");
        g.push(entry.clone());
        if let Err(e) = self.persist(&g) {
            g.pop();
            return Err(e);
        }
        Ok(entry.id)
    }

    /// Records "restore backup `backup_id` to undo this" (optionally limited to `only`).
    pub fn record_backup_restore(
        &self,
        scope: &str,
        step: Option<&str>,
        description: &str,
        backup_id: &str,
        only: Option<Vec<PathBuf>>,
    ) -> Result<String> {
        let payload = serde_json::to_value(BackupRestorePayload { backup_id: backup_id.to_string(), only })?;
        self.record(scope, step, BACKUP_RESTORE, description, payload)
    }

    /// Forgets an entry: the change became permanent or was undone by its owner.
    pub fn complete(&self, id: &str) -> Result<()> {
        let mut g = self.entries.lock().expect("journal");
        let before = g.len();
        g.retain(|e| e.id != id);
        if g.len() != before {
            self.persist(&g)?;
        }
        Ok(())
    }

    pub fn pending(&self) -> Vec<JournalEntry> {
        self.entries.lock().expect("journal").clone()
    }

    pub fn has_pending(&self, scope: &str) -> bool {
        self.entries.lock().expect("journal").iter().any(|e| e.scope == scope)
    }

    /// Undoes matching entries, newest first. Successful ones are removed; failures stay
    /// (with `attempts`/`last_error`) and are reported.
    pub async fn revert_where(&self, filter: impl Fn(&JournalEntry) -> bool) -> RevertReport {
        let _serial = self.revert_lock.lock().await;
        let todo: Vec<JournalEntry> = {
            let g = self.entries.lock().expect("journal");
            g.iter().rev().filter(|e| filter(e)).cloned().collect()
        };
        let mut report = RevertReport::default();
        for entry in todo {
            let handler = self.handlers.read().expect("journal handlers").get(&entry.kind).cloned();
            let result = match handler {
                Some(h) => h.undo(&entry).await,
                None => Err(ErrorPayload::new("core.journal_no_handler", Some(format!("no undo handler for {}", entry.kind)))),
            };
            let mut g = self.entries.lock().expect("journal");
            match result {
                Ok(()) => {
                    g.retain(|e| e.id != entry.id);
                    report.reverted += 1;
                    tracing::info!(id = %entry.id, kind = %entry.kind, "journal entry reverted");
                }
                Err(err) => {
                    if let Some(e) = g.iter_mut().find(|e| e.id == entry.id) {
                        e.attempts += 1;
                        e.last_error = Some(err.to_string());
                    }
                    tracing::error!(id = %entry.id, kind = %entry.kind, %err, "journal revert failed");
                    report.failed.push(JournalFailure { id: entry.id.clone(), kind: entry.kind.clone(), error: err.to_string() });
                }
            }
            if let Err(e) = self.persist(&g) {
                tracing::error!(%e, "journal persist failed");
            }
        }
        report
    }

    pub async fn revert_scope(&self, scope: &str) -> RevertReport {
        self.revert_where(|e| e.scope == scope).await
    }

    pub async fn revert_step(&self, scope: &str, step: &str) -> RevertReport {
        self.revert_where(|e| e.scope == scope && e.step.as_deref() == Some(step)).await
    }

    /// Startup recovery and shutdown cleanup: undo everything still pending.
    pub async fn revert_all(&self) -> RevertReport {
        self.revert_where(|_| true).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    struct Count(Arc<AtomicU32>, bool);
    #[async_trait]
    impl UndoHandler for Count {
        async fn undo(&self, _e: &JournalEntry) -> std::result::Result<(), ErrorPayload> {
            self.0.fetch_add(1, Ordering::SeqCst);
            if self.1 {
                Err(ErrorPayload::new("test.fail", None))
            } else {
                Ok(())
            }
        }
    }

    #[tokio::test]
    async fn replays_after_simulated_crash() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("state/journal.json");
        let store = BackupStore::open(&d.path().join("backups"), None, None).unwrap();
        let target = d.path().join("FiveM.app/mods/x.rpf");
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(&target, b"original").unwrap();

        {
            // Session: back up, journal, then move the mod aside (temporary change)…
            let j = Journal::open(&file).unwrap();
            let b = store.capture(std::slice::from_ref(&target), "preflight", "mods").unwrap();
            j.record_backup_restore("sess-1", Some("mods.compat"), "disable x.rpf", &b.id, None).unwrap();
            std::fs::remove_file(&target).unwrap();
            // …and the launcher dies here: no revert, Journal dropped.
        }
        assert!(!target.exists());

        let j = Journal::open(&file).unwrap();
        assert_eq!(j.pending().len(), 1, "entry survived the crash");
        j.register_backup_undo(store);
        let r = j.revert_all().await;
        assert_eq!(r, RevertReport { reverted: 1, failed: vec![] });
        assert_eq!(std::fs::read(&target).unwrap(), b"original");
        assert!(j.pending().is_empty());
        assert!(Journal::open(&file).unwrap().pending().is_empty(), "cleared on disk too");
    }

    #[tokio::test]
    async fn order_scopes_failures_and_missing_handlers() {
        let d = tempfile::tempdir().unwrap();
        let j = Journal::open(&d.path().join("j.json")).unwrap();
        let ok = Arc::new(AtomicU32::new(0));
        let bad = Arc::new(AtomicU32::new(0));
        j.register_undo("t.ok", Arc::new(Count(ok.clone(), false)));
        j.register_undo("t.bad", Arc::new(Count(bad.clone(), true)));
        j.record("a", Some("s1"), "t.ok", "1", serde_json::json!({})).unwrap();
        j.record("a", Some("s2"), "t.bad", "2", serde_json::json!({})).unwrap();
        j.record("b", None, "t.ok", "3", serde_json::json!({})).unwrap();
        j.record("a", None, "t.unknown", "4", serde_json::json!({})).unwrap();

        let r = j.revert_step("a", "s1").await;
        assert_eq!((r.reverted, ok.load(Ordering::SeqCst)), (1, 1));
        let r = j.revert_scope("a").await;
        assert_eq!(r.reverted, 0);
        assert_eq!(r.failed.len(), 2);
        assert!(j.has_pending("a") && j.has_pending("b"));
        let left = j.pending();
        assert!(left.iter().all(|e| e.scope == "b" || e.attempts == 1));
        let id_b = left.iter().find(|e| e.scope == "b").unwrap().id.clone();
        j.complete(&id_b).unwrap();
        assert!(!j.has_pending("b"));
    }

    #[test]
    fn corrupt_journal_is_moved_aside() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("journal.json");
        std::fs::write(&f, b"{ not json").unwrap();
        let j = Journal::open(&f).unwrap();
        assert!(j.pending().is_empty());
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 1);
    }
}
