//! `mods.db` (SYSTEM.md 2.3 tables + what the reconcile engine needs).
//!
//! ```sql
//! mods(id PK, name, version, kind, category, source_hash, installed_at, enabled, load_order, backup_id, author, warnings_json, preview)
//! mod_files(mod_id, target, target_kind, hash, op, value)   -- target_kind: file|rpf_entry|xml_value
//! profiles(id PK, name, kind, data_json)
//! profile_items(profile_id, mod_id)
//! bases(target PK, existed, hash, value)                  -- state of a target before the first mod touched it
//! archives(path PK, created)                              -- mods\ archives: copied from the game by us?
//! picks(target PK, mod_id)                                -- conflict winner picked by the user
//! resyncs(id PK, at, data_json)                           -- state saved when Repair reset FiveM (undo)
//! ```

use crate::error::Result;
use crate::model::*;
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS mods(
  id TEXT PRIMARY KEY, name TEXT NOT NULL, version TEXT, kind TEXT NOT NULL, category TEXT NOT NULL,
  source_hash TEXT NOT NULL, installed_at INTEGER NOT NULL, enabled INTEGER NOT NULL, load_order INTEGER NOT NULL,
  backup_id TEXT, author TEXT, warnings_json TEXT NOT NULL DEFAULT '[]', preview TEXT
);
CREATE TABLE IF NOT EXISTS mod_files(
  mod_id TEXT NOT NULL, target TEXT NOT NULL, target_kind TEXT NOT NULL, hash TEXT, op TEXT NOT NULL, value TEXT,
  PRIMARY KEY(mod_id, target)
);
CREATE INDEX IF NOT EXISTS mod_files_target ON mod_files(target);
CREATE TABLE IF NOT EXISTS profiles(id TEXT PRIMARY KEY, name TEXT NOT NULL, kind TEXT NOT NULL, data_json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS profile_items(profile_id TEXT NOT NULL, mod_id TEXT NOT NULL, PRIMARY KEY(profile_id, mod_id));
CREATE TABLE IF NOT EXISTS bases(target TEXT PRIMARY KEY, existed INTEGER NOT NULL, hash TEXT, value TEXT);
CREATE TABLE IF NOT EXISTS archives(path TEXT PRIMARY KEY, created INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS picks(target TEXT PRIMARY KEY, mod_id TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS resyncs(id TEXT PRIMARY KEY, at INTEGER NOT NULL, data_json TEXT NOT NULL);
PRAGMA user_version = 1;
"#;

/// One row of `mod_files`: what a mod wants a target to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRow {
    pub mod_id: String,
    pub target: String,
    pub kind: TargetKind,
    /// Content hash of the payload (`file`/`rpf_entry` put), `None` for delete / values.
    pub hash: Option<String>,
    /// `put` | `delete` | `set`
    pub op: String,
    /// `set`: the value.
    pub value: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModRow {
    pub id: String,
    pub name: String,
    pub version: Option<String>,
    pub kind: ModKind,
    pub category: Category,
    pub source_hash: String,
    pub installed_at: i64,
    pub enabled: bool,
    pub load_order: i64,
    pub backup_id: Option<String>,
    pub author: Option<String>,
    pub warnings: Vec<Warning>,
    pub preview: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Base {
    pub existed: bool,
    pub hash: Option<String>,
    pub value: Option<String>,
}

pub struct Db {
    pub conn: Connection,
}

impl Db {
    pub fn open(path: &Path) -> Result<Db> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).map_err(crate::error::ModsError::io(d))?;
        }
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.execute_batch(SCHEMA)?;
        Ok(Db { conn })
    }

    pub fn memory() -> Result<Db> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        Ok(Db { conn })
    }

    // ------------------------------------------------------------------ mods

    fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<ModRow> {
        let warnings: String = r.get(11)?;
        Ok(ModRow {
            id: r.get(0)?,
            name: r.get(1)?,
            version: r.get(2)?,
            kind: ModKind::parse(&r.get::<_, String>(3)?),
            category: Category::parse(&r.get::<_, String>(4)?).unwrap_or(Category::GameplayData),
            source_hash: r.get(5)?,
            installed_at: r.get(6)?,
            enabled: r.get::<_, i64>(7)? != 0,
            load_order: r.get(8)?,
            backup_id: r.get(9)?,
            author: r.get(10)?,
            warnings: serde_json::from_str(&warnings).unwrap_or_default(),
            preview: r.get(12)?,
        })
    }

    const COLS: &'static str = "id, name, version, kind, category, source_hash, installed_at, enabled, load_order, backup_id, author, warnings_json, preview";

    pub fn mods(&self) -> Result<Vec<ModRow>> {
        let mut st = self.conn.prepare(&format!("SELECT {} FROM mods ORDER BY load_order DESC", Self::COLS))?;
        let v = st.query_map([], Self::row)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    pub fn get(&self, id: &str) -> Result<Option<ModRow>> {
        Ok(self.conn.query_row(&format!("SELECT {} FROM mods WHERE id=?1", Self::COLS), [id], Self::row).optional()?)
    }

    pub fn insert_mod(&self, m: &ModRow) -> Result<()> {
        self.conn.execute(
            "INSERT INTO mods(id, name, version, kind, category, source_hash, installed_at, enabled, load_order, backup_id, author, warnings_json, preview)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                m.id,
                m.name,
                m.version,
                m.kind.as_str(),
                m.category.as_str(),
                m.source_hash,
                m.installed_at,
                m.enabled as i64,
                m.load_order,
                m.backup_id,
                m.author,
                serde_json::to_string(&m.warnings)?,
                m.preview
            ],
        )?;
        Ok(())
    }

    pub fn delete_mod(&self, id: &str) -> Result<()> {
        self.conn.execute("DELETE FROM mod_files WHERE mod_id=?1", [id])?;
        self.conn.execute("DELETE FROM profile_items WHERE mod_id=?1", [id])?;
        self.conn.execute("DELETE FROM picks WHERE mod_id=?1", [id])?;
        self.conn.execute("DELETE FROM mods WHERE id=?1", [id])?;
        Ok(())
    }

    pub fn set_enabled(&self, id: &str, on: bool) -> Result<()> {
        self.conn.execute("UPDATE mods SET enabled=?2 WHERE id=?1", params![id, on as i64])?;
        Ok(())
    }

    pub fn set_backup(&self, id: &str, backup: Option<&str>) -> Result<()> {
        self.conn.execute("UPDATE mods SET backup_id=?2 WHERE id=?1", params![id, backup])?;
        Ok(())
    }

    pub fn set_category(&self, id: &str, c: Category) -> Result<()> {
        self.conn.execute("UPDATE mods SET category=?2 WHERE id=?1", params![id, c.as_str()])?;
        Ok(())
    }

    pub fn next_load_order(&self) -> Result<i64> {
        Ok(self.conn.query_row("SELECT COALESCE(MAX(load_order), 0) + 1 FROM mods", [], |r| r.get(0))?)
    }

    /// `ids[0]` = highest priority.
    pub fn set_load_order(&self, ids: &[String]) -> Result<()> {
        let n = ids.len() as i64;
        for (i, id) in ids.iter().enumerate() {
            self.conn.execute("UPDATE mods SET load_order=?2 WHERE id=?1", params![id, n - i as i64])?;
        }
        Ok(())
    }

    // ------------------------------------------------------------------ mod_files

    pub fn put_files(&self, rows: &[FileRow]) -> Result<()> {
        for f in rows {
            self.conn.execute(
                "INSERT OR REPLACE INTO mod_files(mod_id, target, target_kind, hash, op, value) VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
                params![f.mod_id, f.target, f.kind.as_str(), f.hash, f.op, f.value],
            )?;
        }
        Ok(())
    }

    pub fn delete_files(&self, mod_id: &str, targets: &[String]) -> Result<()> {
        for t in targets {
            self.conn.execute("DELETE FROM mod_files WHERE mod_id=?1 AND target=?2", params![mod_id, t])?;
        }
        Ok(())
    }

    fn file_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<FileRow> {
        Ok(FileRow {
            mod_id: r.get(0)?,
            target: r.get(1)?,
            kind: TargetKind::parse(&r.get::<_, String>(2)?),
            hash: r.get(3)?,
            op: r.get(4)?,
            value: r.get(5)?,
        })
    }

    pub fn files_of(&self, mod_id: &str) -> Result<Vec<FileRow>> {
        let mut st = self.conn.prepare("SELECT mod_id, target, target_kind, hash, op, value FROM mod_files WHERE mod_id=?1 ORDER BY target")?;
        let v = st.query_map([mod_id], Self::file_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    pub fn all_files(&self) -> Result<Vec<FileRow>> {
        let mut st = self.conn.prepare("SELECT mod_id, target, target_kind, hash, op, value FROM mod_files ORDER BY target")?;
        let v = st.query_map([], Self::file_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    pub fn files_for(&self, target: &str) -> Result<Vec<FileRow>> {
        let mut st = self.conn.prepare("SELECT mod_id, target, target_kind, hash, op, value FROM mod_files WHERE target=?1")?;
        let v = st.query_map([target], Self::file_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    // ------------------------------------------------------------------ bases / archives / picks

    pub fn base(&self, target: &str) -> Result<Option<Base>> {
        Ok(self
            .conn
            .query_row("SELECT existed, hash, value FROM bases WHERE target=?1", [target], |r| {
                Ok(Base { existed: r.get::<_, i64>(0)? != 0, hash: r.get(1)?, value: r.get(2)? })
            })
            .optional()?)
    }

    pub fn set_base(&self, target: &str, b: &Base) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO bases(target, existed, hash, value) VALUES(?1, ?2, ?3, ?4)",
            params![target, b.existed as i64, b.hash, b.value],
        )?;
        Ok(())
    }

    pub fn update_base_value(&self, target: &str, value: Option<&str>) -> Result<()> {
        self.conn.execute("UPDATE bases SET value=?2 WHERE target=?1", params![target, value])?;
        Ok(())
    }

    pub fn targets_like(&self, prefix: &str) -> Result<Vec<String>> {
        let mut st = self.conn.prepare("SELECT DISTINCT target FROM mod_files WHERE substr(target, 1, length(?1)) = ?1")?;
        let v = st.query_map([prefix], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
        Ok(v)
    }

    pub fn begin(&self) -> Result<()> {
        self.conn.execute_batch("BEGIN IMMEDIATE")?;
        Ok(())
    }
    pub fn commit(&self) -> Result<()> {
        self.conn.execute_batch("COMMIT")?;
        Ok(())
    }
    pub fn rollback(&self) {
        let _ = self.conn.execute_batch("ROLLBACK");
    }

    pub fn delete_base(&self, target: &str) -> Result<()> {
        self.conn.execute("DELETE FROM bases WHERE target=?1", [target])?;
        Ok(())
    }

    pub fn bases_like(&self, prefix: &str) -> Result<Vec<String>> {
        let mut st = self.conn.prepare("SELECT target FROM bases WHERE substr(target, 1, length(?1)) = ?1")?;
        let v = st.query_map([prefix], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
        Ok(v)
    }

    /// Base rows whose key starts with `prefix`.
    pub fn base_rows_like(&self, prefix: &str) -> Result<Vec<(String, Base)>> {
        let mut st = self.conn.prepare("SELECT target, existed, hash, value FROM bases WHERE substr(target, 1, length(?1)) = ?1")?;
        let v = st
            .query_map([prefix], |r| Ok((r.get(0)?, Base { existed: r.get::<_, i64>(1)? != 0, hash: r.get(2)?, value: r.get(3)? })))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    /// Writes a base row, replacing what is there (restoring a saved state).
    pub fn replace_base(&self, target: &str, b: &Base) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO bases(target, existed, hash, value) VALUES(?1, ?2, ?3, ?4)",
            params![target, b.existed as i64, b.hash, b.value],
        )?;
        Ok(())
    }

    pub fn archives(&self) -> Result<Vec<(String, bool)>> {
        let mut st = self.conn.prepare("SELECT path, created FROM archives")?;
        let v = st.query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? != 0)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    pub fn save_resync(&self, id: &str, data_json: &str) -> Result<()> {
        self.conn.execute("INSERT OR REPLACE INTO resyncs(id, at, data_json) VALUES(?1, ?2, ?3)", params![id, l911_core::now_ms(), data_json])?;
        Ok(())
    }

    /// Returns and forgets the state saved under `id`.
    pub fn take_resync(&self, id: &str) -> Result<Option<String>> {
        let v: Option<String> = self.conn.query_row("SELECT data_json FROM resyncs WHERE id=?1", [id], |r| r.get(0)).optional()?;
        self.conn.execute("DELETE FROM resyncs WHERE id=?1", [id])?;
        Ok(v)
    }

    pub fn archive_created(&self, path: &str) -> Result<Option<bool>> {
        Ok(self.conn.query_row("SELECT created FROM archives WHERE path=?1", [path], |r| r.get::<_, i64>(0)).optional()?.map(|v| v != 0))
    }

    pub fn set_archive(&self, path: &str, created: bool) -> Result<()> {
        self.conn.execute("INSERT OR IGNORE INTO archives(path, created) VALUES(?1, ?2)", params![path, created as i64])?;
        Ok(())
    }

    pub fn delete_archive(&self, path: &str) -> Result<()> {
        self.conn.execute("DELETE FROM archives WHERE path=?1", [path])?;
        Ok(())
    }

    pub fn picks(&self) -> Result<Vec<(String, String)>> {
        let mut st = self.conn.prepare("SELECT target, mod_id FROM picks")?;
        let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    pub fn pick(&self, target: &str) -> Result<Option<String>> {
        Ok(self.conn.query_row("SELECT mod_id FROM picks WHERE target=?1", [target], |r| r.get(0)).optional()?)
    }

    pub fn set_pick(&self, target: &str, mod_id: Option<&str>) -> Result<()> {
        match mod_id {
            Some(m) => self.conn.execute("INSERT OR REPLACE INTO picks(target, mod_id) VALUES(?1, ?2)", params![target, m])?,
            None => self.conn.execute("DELETE FROM picks WHERE target=?1", [target])?,
        };
        Ok(())
    }

    // ------------------------------------------------------------------ profiles

    pub fn profiles(&self) -> Result<Vec<Profile>> {
        let mut st = self.conn.prepare("SELECT id, name, kind, data_json FROM profiles ORDER BY name")?;
        let rows = st
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut out = Vec::new();
        for (id, name, kind, data) in rows {
            let data: ProfileData = serde_json::from_str(&data).unwrap_or_default();
            let mut it = self.conn.prepare("SELECT mod_id FROM profile_items WHERE profile_id=?1 ORDER BY mod_id")?;
            let mods = it.query_map([&id], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
            out.push(Profile {
                id,
                name,
                kind: ProfileKind::parse(&kind),
                mods,
                settings_overrides: data.settings_overrides,
                visual_overrides: data.visual_overrides,
                builtin: false,
                keep_mods: data.keep_mods,
                source: None,
                active: false,
                screenshots: Vec::new(),
            });
        }
        Ok(out)
    }

    pub fn save_profile(&self, p: &Profile) -> Result<()> {
        let data = ProfileData { settings_overrides: p.settings_overrides.clone(), visual_overrides: p.visual_overrides.clone(), keep_mods: p.keep_mods };
        self.conn.execute(
            "INSERT OR REPLACE INTO profiles(id, name, kind, data_json) VALUES(?1, ?2, ?3, ?4)",
            params![p.id, p.name, p.kind.as_str(), serde_json::to_string(&data)?],
        )?;
        self.conn.execute("DELETE FROM profile_items WHERE profile_id=?1", [&p.id])?;
        for m in &p.mods {
            self.conn.execute("INSERT OR IGNORE INTO profile_items(profile_id, mod_id) VALUES(?1, ?2)", params![p.id, m])?;
        }
        Ok(())
    }

    pub fn delete_profile(&self, id: &str) -> Result<()> {
        self.conn.execute("DELETE FROM profile_items WHERE profile_id=?1", [id])?;
        self.conn.execute("DELETE FROM profiles WHERE id=?1", [id])?;
        Ok(())
    }
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct ProfileData {
    settings_overrides: Vec<XmlChange>,
    visual_overrides: Vec<VisualChange>,
    keep_mods: bool,
}
