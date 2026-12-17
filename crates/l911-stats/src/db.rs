//! `stats.db` (SYSTEM.md 2.7). `play_sessions` and `events_log` follow the spec; the extra columns
//! (`game_id`, running perf counters, `last_seen_at`, …) let a session survive a launcher restart,
//! and `crashes` keeps what is needed for the crash breakdowns.

use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{de::DeserializeOwned, Serialize};

use crate::model::{ClearReport, CrashRecord, EndReason, EventFilter, EventRow, EventsPage, KindCount, PageReq, Session, Window};

pub type DbResult<T> = rusqlite::Result<T>;

const SCHEMA_VERSION: i32 = 1;

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS play_sessions(
    id INTEGER PRIMARY KEY,
    game_id INTEGER NOT NULL,
    started_at INTEGER NOT NULL,
    ended_at INTEGER,
    server_key TEXT,
    server_name TEXT,
    endpoint TEXT,
    profile_id TEXT,
    build INTEGER,
    pid INTEGER,
    avg_fps REAL,
    low1 REAL,
    avg_ping REAL,
    perf_n INTEGER NOT NULL DEFAULT 0,
    ping_n INTEGER NOT NULL DEFAULT 0,
    crashed INTEGER NOT NULL DEFAULT 0,
    end_reason TEXT,
    mods_json TEXT NOT NULL DEFAULT '[]',
    last_seen_at INTEGER
);
CREATE INDEX IF NOT EXISTS play_sessions_started ON play_sessions(started_at);
CREATE INDEX IF NOT EXISTS play_sessions_open ON play_sessions(ended_at) WHERE ended_at IS NULL;
CREATE TABLE IF NOT EXISTS events_log(
    id INTEGER PRIMARY KEY,
    at INTEGER NOT NULL,
    kind TEXT NOT NULL,
    payload_json TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS events_log_at ON events_log(at);
CREATE INDEX IF NOT EXISTS events_log_kind_at ON events_log(kind, at);
CREATE TABLE IF NOT EXISTS crashes(
    crash_id TEXT PRIMARY KEY,
    at INTEGER NOT NULL,
    session_id INTEGER,
    server_key TEXT,
    server_name TEXT,
    profile_id TEXT,
    build INTEGER,
    mods_json TEXT NOT NULL DEFAULT '[]',
    signature TEXT,
    source TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS crashes_at ON crashes(at);
CREATE TABLE IF NOT EXISTS state(
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
"#;

/// A session row plus the bookkeeping the recorder needs after a restart.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredSession {
    pub session: Session,
    pub pid: Option<u32>,
    pub perf_n: u32,
    pub ping_n: u32,
    pub last_seen_at: Option<i64>,
}

/// Server identity a session is attached to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerRef {
    pub endpoint: String,
    pub key: Option<String>,
    pub name: Option<String>,
}

/// What a new session row starts with.
#[derive(Debug, Clone, Default)]
pub struct NewSession<'a> {
    pub game_id: Option<i64>,
    pub started_at: i64,
    pub server: Option<&'a ServerRef>,
    pub profile_id: Option<&'a str>,
    pub build: Option<u32>,
    pub pid: Option<u32>,
    pub mods: &'a [String],
}

/// Running performance averages of an open session.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PerfAcc {
    pub fps: Option<f32>,
    pub low1: Option<f32>,
    pub perf_n: u32,
    pub ping: Option<f32>,
    pub ping_n: u32,
}

pub struct Db {
    conn: Connection,
}

const SESSION_COLS: &str = "id, game_id, started_at, ended_at, server_key, server_name, endpoint, profile_id, build, pid, \
                            avg_fps, low1, avg_ping, perf_n, ping_n, crashed, end_reason, mods_json, last_seen_at";

fn mods_from(json: String) -> Vec<String> {
    serde_json::from_str(&json).unwrap_or_default()
}

fn mods_json(mods: &[String]) -> String {
    serde_json::to_string(mods).unwrap_or_else(|_| "[]".into())
}

fn session_row(r: &Row<'_>, now: i64) -> DbResult<StoredSession> {
    let started_at: i64 = r.get(2)?;
    let ended_at: Option<i64> = r.get(3)?;
    let end = ended_at.unwrap_or(now).max(started_at);
    Ok(StoredSession {
        session: Session {
            id: r.get(0)?,
            game_id: r.get(1)?,
            started_at,
            ended_at,
            duration_s: (end - started_at) / 1000,
            server_key: r.get(4)?,
            server_name: r.get(5)?,
            endpoint: r.get(6)?,
            profile_id: r.get(7)?,
            build: r.get(8)?,
            avg_fps: r.get(10)?,
            low1: r.get(11)?,
            avg_ping: r.get(12)?,
            crashed: r.get::<_, i64>(15)? != 0,
            end_reason: r.get::<_, Option<String>>(16)?.as_deref().and_then(EndReason::parse),
            mods: mods_from(r.get(17)?),
        },
        pid: r.get(9)?,
        perf_n: r.get(13)?,
        ping_n: r.get(14)?,
        last_seen_at: r.get(18)?,
    })
}

fn crash_row(r: &Row<'_>) -> DbResult<CrashRecord> {
    Ok(CrashRecord {
        crash_id: r.get(0)?,
        at: r.get(1)?,
        session_id: r.get(2)?,
        server_key: r.get(3)?,
        server_name: r.get(4)?,
        profile_id: r.get(5)?,
        build: r.get(6)?,
        mods: mods_from(r.get(7)?),
        signature: r.get(8)?,
        source: r.get(9)?,
    })
}

const CRASH_COLS: &str = "crash_id, at, session_id, server_key, server_name, profile_id, build, mods_json, signature, source";

impl Db {
    pub fn open(path: &Path) -> DbResult<Db> {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> DbResult<Db> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> DbResult<Db> {
        conn.execute_batch(SCHEMA)?;
        let v: i32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if v < SCHEMA_VERSION {
            conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        }
        Ok(Db { conn })
    }

    // ---- events_log ----

    pub fn insert_event(&self, at: i64, kind: &str, payload_json: &str) -> DbResult<i64> {
        self.conn.execute("INSERT INTO events_log(at, kind, payload_json) VALUES(?1, ?2, ?3)", params![at, kind, payload_json])?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn events(&self, filter: &EventFilter, page: PageReq) -> DbResult<EventsPage> {
        let mut clauses: Vec<String> = Vec::new();
        let mut args: Vec<rusqlite::types::Value> = Vec::new();
        if let Some(s) = filter.since {
            clauses.push("at >= ?".into());
            args.push(s.into());
        }
        if let Some(u) = filter.until {
            clauses.push("at <= ?".into());
            args.push(u.into());
        }
        if !filter.kinds.is_empty() {
            clauses.push(format!("kind IN ({})", vec!["?"; filter.kinds.len()].join(",")));
            args.extend(filter.kinds.iter().map(|k| rusqlite::types::Value::from(k.clone())));
        }
        let where_ = if clauses.is_empty() { String::new() } else { format!("WHERE {}", clauses.join(" AND ")) };
        let total: u32 = self.conn.query_row(&format!("SELECT COUNT(*) FROM events_log {where_}"), rusqlite::params_from_iter(args.iter()), |r| r.get(0))?;
        let limit = page.limit.clamp(1, 500);
        let mut st = self.conn.prepare(&format!(
            "SELECT id, at, kind, payload_json FROM events_log {where_} ORDER BY at DESC, id DESC LIMIT {limit} OFFSET {}",
            page.offset
        ))?;
        let rows = st
            .query_map(rusqlite::params_from_iter(args.iter()), |r| Ok(EventRow { id: r.get(0)?, at: r.get(1)?, kind: r.get(2)?, payload_json: r.get(3)? }))?
            .collect::<DbResult<Vec<_>>>()?;
        let mut st = self.conn.prepare("SELECT kind, COUNT(*) FROM events_log GROUP BY kind ORDER BY COUNT(*) DESC, kind")?;
        let kinds = st.query_map([], |r| Ok(KindCount { kind: r.get(0)?, count: r.get(1)? }))?.collect::<DbResult<Vec<_>>>()?;
        Ok(EventsPage { rows, total, kinds })
    }

    // ---- play_sessions ----

    pub fn session_open(&self, s: &NewSession<'_>) -> DbResult<i64> {
        self.conn.execute(
            "INSERT INTO play_sessions(game_id, started_at, server_key, server_name, endpoint, profile_id, build, pid, mods_json, last_seen_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?2)",
            params![
                s.game_id.unwrap_or(0),
                s.started_at,
                s.server.and_then(|x| x.key.clone()),
                s.server.and_then(|x| x.name.clone()),
                s.server.map(|x| x.endpoint.clone()),
                s.profile_id,
                s.build,
                s.pid,
                mods_json(s.mods),
            ],
        )?;
        let id = self.conn.last_insert_rowid();
        if s.game_id.is_none() {
            self.conn.execute("UPDATE play_sessions SET game_id = id WHERE id = ?1", [id])?;
        }
        Ok(id)
    }

    /// A finished session from another section's history (backfill). Its own `game_id`.
    pub fn session_insert_closed(&self, s: &NewSession<'_>, ended_at: i64, reason: EndReason) -> DbResult<i64> {
        let id = self.session_open(s)?;
        self.session_close(id, ended_at, reason)?;
        Ok(id)
    }

    /// Any recorded session overlapping `[start, end]` (an open one counts up to its heartbeat).
    pub fn session_overlaps(&self, start: i64, end: i64) -> DbResult<bool> {
        self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM play_sessions WHERE started_at <= ?2 AND COALESCE(ended_at, last_seen_at, started_at) >= ?1)",
            params![start, end],
            |r| r.get(0),
        )
    }

    /// Crashes without a session that happened in `[start, end + grace]` now belong to session `id`
    /// (which is marked crashed). Returns how many.
    pub fn crashes_link_orphans(&self, id: i64, start: i64, end: i64, grace: i64) -> DbResult<u32> {
        let n = self.conn.execute(
            "UPDATE crashes SET session_id = ?1,
                server_key = COALESCE(server_key, (SELECT server_key FROM play_sessions WHERE id = ?1)),
                server_name = COALESCE(server_name, (SELECT server_name FROM play_sessions WHERE id = ?1)),
                build = COALESCE(build, (SELECT build FROM play_sessions WHERE id = ?1))
             WHERE session_id IS NULL AND at >= ?2 AND at <= ?3",
            params![id, start, end + grace],
        )?;
        if n > 0 {
            self.session_mark_crashed(id)?;
        }
        Ok(n as u32)
    }

    pub fn session_set_server(&self, id: i64, server: &ServerRef) -> DbResult<()> {
        self.conn.execute(
            "UPDATE play_sessions SET server_key = ?2, server_name = COALESCE(?3, server_name), endpoint = ?4 WHERE id = ?1",
            params![id, server.key, server.name, server.endpoint],
        )?;
        Ok(())
    }

    pub fn session_flush(&self, id: i64, acc: &PerfAcc, last_seen_at: i64) -> DbResult<()> {
        self.conn.execute(
            "UPDATE play_sessions SET avg_fps = ?2, low1 = ?3, perf_n = ?4, avg_ping = ?5, ping_n = ?6, last_seen_at = MAX(COALESCE(last_seen_at, 0), ?7) WHERE id = ?1",
            params![id, acc.fps, acc.low1, acc.perf_n, acc.ping, acc.ping_n, last_seen_at],
        )?;
        Ok(())
    }

    pub fn session_close(&self, id: i64, ended_at: i64, reason: EndReason) -> DbResult<()> {
        self.conn.execute(
            "UPDATE play_sessions SET ended_at = MAX(started_at, ?2), end_reason = ?3, last_seen_at = MAX(COALESCE(last_seen_at, 0), ?2) WHERE id = ?1",
            params![id, ended_at, reason.as_str()],
        )?;
        Ok(())
    }

    /// Marks a crash; a session already closed as `exit`/`lost` ended because of it.
    pub fn session_mark_crashed(&self, id: i64) -> DbResult<()> {
        self.conn.execute(
            "UPDATE play_sessions SET crashed = 1, end_reason = CASE WHEN end_reason IN ('exit', 'lost') THEN 'crash' ELSE end_reason END WHERE id = ?1",
            [id],
        )?;
        Ok(())
    }

    /// Folds session `from` into `into` (a short tail with no server after a disconnect):
    /// `into` now ends where `from` ended, keeps a crash, and owns `from`'s crashes.
    pub fn session_merge_into(&self, from: i64, into: i64, ended_at: i64, reason: EndReason) -> DbResult<()> {
        let tx = self.conn.unchecked_transaction()?;
        let crashed: i64 = tx.query_row("SELECT crashed FROM play_sessions WHERE id = ?1", [from], |r| r.get(0)).optional()?.unwrap_or(0);
        tx.execute(
            "UPDATE play_sessions SET ended_at = MAX(started_at, ?2), end_reason = ?3, crashed = MAX(crashed, ?4), last_seen_at = MAX(COALESCE(last_seen_at, 0), ?2) WHERE id = ?1",
            params![into, ended_at, reason.as_str(), crashed],
        )?;
        tx.execute("UPDATE crashes SET session_id = ?2 WHERE session_id = ?1", params![from, into])?;
        tx.execute("DELETE FROM play_sessions WHERE id = ?1", [from])?;
        tx.commit()
    }

    pub fn session(&self, id: i64, now: i64) -> DbResult<Option<StoredSession>> {
        self.conn
            .query_row(&format!("SELECT {SESSION_COLS} FROM play_sessions WHERE id = ?1"), [id], |r| session_row(r, now))
            .optional()
    }

    /// Sessions left open (launcher closed while the game ran), oldest first.
    pub fn open_sessions(&self, now: i64) -> DbResult<Vec<StoredSession>> {
        let mut st = self.conn.prepare(&format!("SELECT {SESSION_COLS} FROM play_sessions WHERE ended_at IS NULL ORDER BY started_at, id"))?;
        let rows = st.query_map([], |r| session_row(r, now))?.collect();
        rows
    }

    /// The latest session that covers `at` (± `grace_ms` after its end: a dump can be finished
    /// after the game process is gone).
    pub fn session_at(&self, at: i64, grace_ms: i64, now: i64) -> DbResult<Option<StoredSession>> {
        self.conn
            .query_row(
                &format!(
                    "SELECT {SESSION_COLS} FROM play_sessions
                     WHERE started_at <= ?1 AND (ended_at IS NULL OR ended_at + ?2 >= ?1)
                     ORDER BY started_at DESC, id DESC LIMIT 1"
                ),
                params![at, grace_ms],
                |r| session_row(r, now),
            )
            .optional()
    }

    /// Sessions that overlap the window, oldest first.
    pub fn sessions_in(&self, w: Window, now: i64) -> DbResult<Vec<Session>> {
        let mut st = self.conn.prepare(&format!(
            "SELECT {SESSION_COLS} FROM play_sessions
             WHERE started_at <= ?2 AND (?1 IS NULL OR COALESCE(ended_at, ?3) >= ?1)
             ORDER BY started_at, id"
        ))?;
        let rows = st.query_map(params![w.since, w.until, now], |r| session_row(r, now).map(|s| s.session))?.collect();
        rows
    }

    // ---- crashes ----

    pub fn crash(&self, crash_id: &str) -> DbResult<Option<CrashRecord>> {
        self.conn.query_row(&format!("SELECT {CRASH_COLS} FROM crashes WHERE crash_id = ?1"), [crash_id], crash_row).optional()
    }

    pub fn crash_insert(&self, c: &CrashRecord) -> DbResult<bool> {
        let n = self.conn.execute(
            "INSERT OR IGNORE INTO crashes(crash_id, at, session_id, server_key, server_name, profile_id, build, mods_json, signature, source)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![c.crash_id, c.at, c.session_id, c.server_key, c.server_name, c.profile_id, c.build, mods_json(&c.mods), c.signature, c.source],
        )?;
        Ok(n > 0)
    }

    /// Fills fields that are still empty; returns whether anything changed.
    pub fn crash_fill(&self, c: &CrashRecord) -> DbResult<bool> {
        let n = self.conn.execute(
            "UPDATE crashes SET
                session_id = COALESCE(session_id, ?2), server_key = COALESCE(server_key, ?3), server_name = COALESCE(server_name, ?4),
                profile_id = COALESCE(profile_id, ?5), build = COALESCE(build, ?6), signature = COALESCE(signature, ?7),
                mods_json = CASE WHEN mods_json = '[]' THEN ?8 ELSE mods_json END
             WHERE crash_id = ?1 AND (
                (session_id IS NULL AND ?2 IS NOT NULL) OR (server_key IS NULL AND ?3 IS NOT NULL) OR (server_name IS NULL AND ?4 IS NOT NULL)
                OR (profile_id IS NULL AND ?5 IS NOT NULL) OR (build IS NULL AND ?6 IS NOT NULL) OR (signature IS NULL AND ?7 IS NOT NULL)
                OR (mods_json = '[]' AND ?8 != '[]'))",
            params![c.crash_id, c.session_id, c.server_key, c.server_name, c.profile_id, c.build, c.signature, mods_json(&c.mods)],
        )?;
        Ok(n > 0)
    }

    pub fn crashes_in(&self, w: Window) -> DbResult<Vec<CrashRecord>> {
        let mut st = self.conn.prepare(&format!("SELECT {CRASH_COLS} FROM crashes WHERE (?1 IS NULL OR at >= ?1) AND at <= ?2 ORDER BY at"))?;
        let rows = st.query_map(params![w.since, w.until], crash_row)?.collect();
        rows
    }

    // ---- misc ----

    pub fn counts(&self) -> DbResult<(u32, u32, u32, u32)> {
        let q = |sql: &str| self.conn.query_row(sql, [], |r| r.get::<_, u32>(0));
        Ok((
            q("SELECT COUNT(*) FROM play_sessions")?,
            q("SELECT COUNT(*) FROM events_log")?,
            q("SELECT COUNT(*) FROM crashes")?,
            q("SELECT COUNT(*) FROM crashes WHERE source = 'import'")?,
        ))
    }

    pub fn first_session_at(&self) -> DbResult<Option<i64>> {
        self.conn.query_row("SELECT MIN(started_at) FROM play_sessions", [], |r| r.get(0))
    }

    /// Deletes every recorded session, event and crash. `state` (active mods and profile) is kept:
    /// it is the launcher's current setup, not history.
    pub fn clear(&self) -> DbResult<ClearReport> {
        let (sessions, events, crashes, _) = self.counts()?;
        let tx = self.conn.unchecked_transaction()?;
        tx.execute_batch("DELETE FROM play_sessions; DELETE FROM events_log; DELETE FROM crashes;")?;
        tx.commit()?;
        // Give the space back: the user asked for the data to be gone.
        let _ = self.conn.execute_batch("VACUUM;");
        Ok(ClearReport { sessions, events, crashes })
    }

    pub fn state_get<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        let v: String = self.conn.query_row("SELECT value FROM state WHERE key = ?1", [key], |r| r.get(0)).optional().ok()??;
        serde_json::from_str(&v).ok()
    }

    pub fn state_set<T: Serialize>(&self, key: &str, value: &T) -> DbResult<()> {
        let v = serde_json::to_string(value).unwrap_or_else(|_| "null".into());
        self.conn.execute("INSERT INTO state(key, value) VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value", params![key, v])?;
        Ok(())
    }

    /// Several writes as one transaction (seeding, imports).
    pub fn transaction<T>(&self, f: impl FnOnce() -> DbResult<T>) -> DbResult<T> {
        self.conn.execute_batch("BEGIN")?;
        match f() {
            Ok(v) => {
                self.conn.execute_batch("COMMIT")?;
                Ok(v)
            }
            Err(e) => {
                let _ = self.conn.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{EventFilter, PageReq};

    #[test]
    fn schema_reopens_and_sessions_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db").join("stats.db");
        let id = {
            let db = Db::open(&path).unwrap();
            let srv = ServerRef { endpoint: "1.2.3.4:30120".into(), key: Some("abc".into()), name: Some("City".into()) };
            let mods = vec!["cars".to_string()];
            let id = db
                .session_open(&NewSession { started_at: 1_000, server: Some(&srv), profile_id: Some("cine"), build: Some(3258), pid: Some(7), mods: &mods, ..Default::default() })
                .unwrap();
            db.session_flush(id, &PerfAcc { fps: Some(90.0), low1: Some(60.0), perf_n: 10, ping: None, ping_n: 0 }, 5_000).unwrap();
            id
        };
        let db = Db::open(&path).unwrap();
        let open = db.open_sessions(11_000).unwrap();
        assert_eq!(open.len(), 1);
        let s = &open[0];
        assert_eq!(s.session.game_id, id);
        assert_eq!(s.session.duration_s, 10);
        assert_eq!(s.session.mods, vec!["cars"]);
        assert_eq!((s.pid, s.perf_n, s.last_seen_at), (Some(7), 10, Some(5_000)));
        db.session_close(id, 61_000, EndReason::Exit).unwrap();
        assert!(db.open_sessions(0).unwrap().is_empty());
        let s = db.session(id, 0).unwrap().unwrap().session;
        assert_eq!((s.duration_s, s.end_reason), (60, Some(EndReason::Exit)));
    }

    #[test]
    fn events_filter_and_page() {
        let db = Db::open_in_memory().unwrap();
        for i in 0..30 {
            db.insert_event(i * 10, if i % 3 == 0 { "GameStarted" } else { "Notify" }, "{}").unwrap();
        }
        let p = db.events(&EventFilter::default(), PageReq { offset: 0, limit: 5 }).unwrap();
        assert_eq!((p.total, p.rows.len(), p.rows[0].at), (30, 5, 290));
        let p = db.events(&EventFilter { kinds: vec!["GameStarted".into()], since: Some(100), until: None }, PageReq { offset: 1, limit: 50 }).unwrap();
        assert_eq!(p.total, 6);
        assert_eq!(p.rows.len(), 5);
        assert_eq!(p.kinds[0], KindCount { kind: "Notify".into(), count: 20 });
    }

    #[test]
    fn clear_keeps_state() {
        let db = Db::open_in_memory().unwrap();
        db.state_set("profile_id", &"cine").unwrap();
        db.insert_event(1, "Notify", "{}").unwrap();
        db.session_open(&NewSession { started_at: 1, ..Default::default() }).unwrap();
        let r = db.clear().unwrap();
        assert_eq!((r.sessions, r.events, r.crashes), (1, 1, 0));
        assert_eq!(db.counts().unwrap(), (0, 0, 0, 0));
        assert_eq!(db.state_get::<String>("profile_id").as_deref(), Some("cine"));
    }
}
