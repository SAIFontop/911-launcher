//! `crash.db` (SYSTEM.md 2.5): the spec's `crashes` + `crash_mods`, plus what pattern detection
//! needs (`sessions`, `session_mods`) and a small key/value `state` table.

use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};

use crate::model::{Confidence, CrashReport, CrashSummary};
use crate::patterns::{CrashFactors, SessionFactors};

const MIGRATIONS: &[&str] = &[r#"
CREATE TABLE crashes(
    id TEXT PRIMARY KEY,
    at INTEGER NOT NULL,
    dump_path TEXT NOT NULL UNIQUE,
    signature TEXT NOT NULL,
    exception_code TEXT,
    module TEXT,
    offset TEXT,
    build INTEGER,
    fivem_name TEXT,
    server_key TEXT,
    profile_id TEXT,
    vram_mb INTEGER,
    kb_id TEXT,
    confidence TEXT NOT NULL,
    summary TEXT NOT NULL,
    -- additions to the spec columns
    short_signature TEXT NOT NULL,
    server_name TEXT,
    report_json TEXT NOT NULL,
    analyzer_version INTEGER NOT NULL
);
CREATE INDEX crashes_at ON crashes(at);
CREATE INDEX crashes_signature ON crashes(signature);
CREATE TABLE crash_mods(crash_id TEXT NOT NULL REFERENCES crashes(id) ON DELETE CASCADE, mod_id TEXT NOT NULL, PRIMARY KEY(crash_id, mod_id));
CREATE TABLE sessions(
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    started_at INTEGER NOT NULL,
    ended_at INTEGER,
    server_key TEXT,
    profile_id TEXT,
    build INTEGER,
    crashed INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE session_mods(session_id INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE, mod_id TEXT NOT NULL, PRIMARY KEY(session_id, mod_id));
CREATE TABLE state(key TEXT PRIMARY KEY, value TEXT NOT NULL);
"#];

pub struct Db {
    conn: Connection,
}

#[derive(Debug, Clone)]
pub struct StoredCrash {
    pub report: CrashReport,
    pub dump_path: String,
    pub server_key: Option<String>,
    pub profile_id: Option<String>,
    pub mods: Vec<String>,
}

impl Db {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        Self::init(Connection::open(path)?)
    }

    pub fn memory() -> rusqlite::Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> rusqlite::Result<Self> {
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON; PRAGMA busy_timeout=3000;")?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        for (i, m) in MIGRATIONS.iter().enumerate().skip(version as usize) {
            conn.execute_batch(&format!("BEGIN; {m} PRAGMA user_version = {}; COMMIT;", i + 1))?;
        }
        Ok(Db { conn })
    }

    pub fn upsert(&self, c: &StoredCrash) -> rusqlite::Result<()> {
        let r = &c.report;
        let dump = r.dump.as_ref();
        let json = serde_json::to_string(r).expect("report serialises");
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO crashes(id, at, dump_path, signature, exception_code, module, offset, build, fivem_name, server_key, profile_id,
                vram_mb, kb_id, confidence, summary, short_signature, server_name, report_json, analyzer_version)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19)
             ON CONFLICT(id) DO UPDATE SET at=excluded.at, dump_path=excluded.dump_path, signature=excluded.signature,
                exception_code=excluded.exception_code, module=excluded.module, offset=excluded.offset, build=excluded.build,
                fivem_name=excluded.fivem_name, server_key=excluded.server_key, profile_id=excluded.profile_id,
                vram_mb=excluded.vram_mb, kb_id=excluded.kb_id, confidence=excluded.confidence, summary=excluded.summary,
                short_signature=excluded.short_signature, server_name=excluded.server_name, report_json=excluded.report_json,
                analyzer_version=excluded.analyzer_version",
            params![
                r.id,
                r.at as i64,
                c.dump_path,
                r.signature,
                dump.map(|d| d.exception_code.clone()),
                dump.and_then(|d| d.module.clone()),
                dump.and_then(|d| d.offset.clone()),
                r.fivem.build,
                r.fivem.name,
                c.server_key,
                c.profile_id,
                r.memory.vram_mb,
                r.primary.as_ref().map(|p| p.kb_id.clone()),
                r.confidence.as_str(),
                r.summary,
                r.short_signature,
                r.context.server_name,
                json,
                r.analyzer_version,
            ],
        )?;
        tx.execute("DELETE FROM crash_mods WHERE crash_id = ?1", [&r.id])?;
        for m in &c.mods {
            tx.execute("INSERT OR IGNORE INTO crash_mods(crash_id, mod_id) VALUES (?1, ?2)", params![r.id, m])?;
        }
        tx.commit()
    }

    pub fn has_dump(&self, dump_path: &str, min_version: u32) -> rusqlite::Result<bool> {
        self.conn
            .query_row(
                "SELECT 1 FROM crashes WHERE dump_path = ?1 AND analyzer_version >= ?2",
                params![dump_path, min_version],
                |_| Ok(()),
            )
            .optional()
            .map(|o| o.is_some())
    }

    pub fn list(&self, since: Option<i64>) -> rusqlite::Result<Vec<CrashSummary>> {
        let mut st = self.conn.prepare(
            "SELECT c.id, c.at, c.signature, c.short_signature, c.exception_code, c.module, c.offset, c.build, c.fivem_name,
                    c.server_key, c.server_name, c.kb_id, c.confidence, c.summary,
                    (SELECT COUNT(*) FROM crashes o WHERE o.signature = c.signature AND o.id <> c.id)
             FROM crashes c WHERE ?1 IS NULL OR c.at >= ?1 ORDER BY c.at DESC",
        )?;
        let rows = st.query_map([since], |r| {
            Ok(CrashSummary {
                id: r.get(0)?,
                at: r.get::<_, i64>(1)? as f64,
                signature: r.get(2)?,
                short_signature: r.get(3)?,
                exception_code: r.get::<_, Option<String>>(4)?.unwrap_or_default(),
                module: r.get(5)?,
                offset: r.get(6)?,
                build: r.get(7)?,
                fivem_name: r.get(8)?,
                server_key: r.get(9)?,
                server_name: r.get(10)?,
                kb_id: r.get(11)?,
                confidence: Confidence::parse(&r.get::<_, String>(12)?),
                summary: r.get(13)?,
                title_en: None,
                title_ar: None,
                same_signature: r.get(14)?,
            })
        })?;
        rows.collect()
    }

    pub fn get(&self, id: &str) -> rusqlite::Result<Option<StoredCrash>> {
        let row: Option<(String, String, Option<String>, Option<String>)> = self
            .conn
            .query_row("SELECT report_json, dump_path, server_key, profile_id FROM crashes WHERE id = ?1", [id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })
            .optional()?;
        let Some((json, dump_path, server_key, profile_id)) = row else { return Ok(None) };
        let Ok(report) = serde_json::from_str::<CrashReport>(&json) else { return Ok(None) };
        let mods = self.crash_mods(id)?;
        Ok(Some(StoredCrash { report, dump_path, server_key, profile_id, mods }))
    }

    fn crash_mods(&self, id: &str) -> rusqlite::Result<Vec<String>> {
        let mut st = self.conn.prepare("SELECT mod_id FROM crash_mods WHERE crash_id = ?1 ORDER BY mod_id")?;
        let r = st.query_map([id], |r| r.get(0))?.collect();
        r
    }

    pub fn count(&self) -> rusqlite::Result<u32> {
        self.conn.query_row("SELECT COUNT(*) FROM crashes", [], |r| r.get(0))
    }

    pub fn ids(&self) -> rusqlite::Result<Vec<String>> {
        let mut st = self.conn.prepare("SELECT id FROM crashes")?;
        let r = st.query_map([], |r| r.get(0))?.collect();
        r
    }

    // ---- sessions (pattern denominators) ----

    pub fn session_start(&self, at: i64, server_key: Option<&str>, profile_id: Option<&str>, build: Option<u32>, mods: &[String]) -> rusqlite::Result<i64> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO sessions(started_at, server_key, profile_id, build) VALUES (?1, ?2, ?3, ?4)",
            params![at, server_key, profile_id, build],
        )?;
        let id = tx.last_insert_rowid();
        for m in mods {
            tx.execute("INSERT OR IGNORE INTO session_mods(session_id, mod_id) VALUES (?1, ?2)", params![id, m])?;
        }
        tx.commit()?;
        Ok(id)
    }

    pub fn session_set_server(&self, id: i64, server_key: Option<&str>) -> rusqlite::Result<()> {
        self.conn.execute("UPDATE sessions SET server_key = ?2 WHERE id = ?1", params![id, server_key]).map(|_| ())
    }

    pub fn session_end(&self, id: i64, at: i64, crashed: bool) -> rusqlite::Result<()> {
        self.conn
            .execute("UPDATE sessions SET ended_at = ?2, crashed = MAX(crashed, ?3) WHERE id = ?1", params![id, at, crashed as i64])
            .map(|_| ())
    }

    pub fn session_mark_crashed(&self, id: i64) -> rusqlite::Result<()> {
        self.conn.execute("UPDATE sessions SET crashed = 1 WHERE id = ?1", [id]).map(|_| ())
    }

    pub fn sessions(&self) -> rusqlite::Result<Vec<SessionFactors>> {
        let mut st = self.conn.prepare("SELECT id, server_key, profile_id, build FROM sessions")?;
        let mut out: Vec<SessionFactors> = st
            .query_map([], |r| {
                Ok(SessionFactors { id: r.get(0)?, server_key: r.get(1)?, profile_id: r.get(2)?, build: r.get(3)?, mods: vec![] })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut st = self.conn.prepare("SELECT session_id, mod_id FROM session_mods")?;
        let pairs: Vec<(i64, String)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        for (sid, m) in pairs {
            if let Some(s) = out.iter_mut().find(|s| s.id == sid) {
                s.mods.push(m);
            }
        }
        Ok(out)
    }

    pub fn crash_factors(&self) -> rusqlite::Result<Vec<CrashFactors>> {
        let mut st = self.conn.prepare("SELECT id, server_key, server_name, profile_id, build FROM crashes")?;
        let mut out: Vec<CrashFactors> = st
            .query_map([], |r| {
                Ok(CrashFactors {
                    id: r.get(0)?,
                    server_key: r.get(1)?,
                    server_name: r.get(2)?,
                    profile_id: r.get(3)?,
                    build: r.get(4)?,
                    mods: vec![],
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut st = self.conn.prepare("SELECT crash_id, mod_id FROM crash_mods")?;
        let pairs: Vec<(String, String)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        for (cid, m) in pairs {
            if let Some(c) = out.iter_mut().find(|c| c.id == cid) {
                c.mods.push(m);
            }
        }
        Ok(out)
    }

    // ---- state ----

    pub fn state_get<T: serde::de::DeserializeOwned>(&self, key: &str) -> Option<T> {
        let v: String = self.conn.query_row("SELECT value FROM state WHERE key = ?1", [key], |r| r.get(0)).optional().ok()??;
        serde_json::from_str(&v).ok()
    }

    pub fn state_set<T: serde::Serialize>(&self, key: &str, value: &T) -> rusqlite::Result<()> {
        let v = serde_json::to_string(value).expect("state serialises");
        self.conn
            .execute("INSERT INTO state(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value", params![key, v])
            .map(|_| ())
    }
}
