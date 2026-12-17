//! `servers.db` (SYSTEM.md 2.1 "الجداول"). One connection behind a mutex; WAL.

use crate::model::{ConnectionRecord, ConnectionSource, FavoriteView, KnownEndpoint, Sample, Server, ServerChange};
use l911_core::events::EndpointKind;
use crate::text::iso;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashMap;
use std::path::Path;

pub const DAY_MS: i64 = 86_400_000;
pub const HOUR_MS: i64 = 3_600_000;
/// Raw samples kept this long, then averaged per hour.
pub const RAW_KEEP_MS: i64 = 7 * DAY_MS;
/// Samples older than this are deleted.
pub const MAX_KEEP_MS: i64 = 90 * DAY_MS;

const SCHEMA_VERSION: i32 = 2;
const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS servers(
    key TEXT PRIMARY KEY,
    name_plain TEXT NOT NULL,
    data_json TEXT NOT NULL,
    endpoint TEXT,
    endpoint_kind TEXT,
    country TEXT,
    asn TEXT,
    framework TEXT,
    pure_level INTEGER,
    enforce_build INTEGER,
    updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS favorites(
    key TEXT PRIMARY KEY,
    position INTEGER NOT NULL,
    profile_id TEXT,
    added_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS server_samples(
    key TEXT NOT NULL,
    at INTEGER NOT NULL,
    clients INTEGER NOT NULL,
    ping_ms INTEGER
);
CREATE INDEX IF NOT EXISTS server_samples_key_at ON server_samples(key, at);
CREATE TABLE IF NOT EXISTS server_changes(
    key TEXT NOT NULL,
    at INTEGER NOT NULL,
    field TEXT NOT NULL,
    old TEXT,
    new TEXT
);
CREATE INDEX IF NOT EXISTS server_changes_key_at ON server_changes(key, at);
CREATE TABLE IF NOT EXISTS known_endpoints(
    key TEXT NOT NULL,
    endpoint TEXT NOT NULL,
    source TEXT NOT NULL CHECK (source IN ('api','log')),
    first_seen INTEGER NOT NULL,
    last_seen INTEGER NOT NULL,
    PRIMARY KEY (key, endpoint, source)
);
-- v2: connection history (connections.rs). `last_seen_at` is the heartbeat of a live row.
CREATE TABLE IF NOT EXISTS connections(
    id INTEGER PRIMARY KEY,
    connected_at INTEGER NOT NULL,
    disconnected_at INTEGER,
    last_seen_at INTEGER NOT NULL,
    reason TEXT,
    endpoint TEXT,
    endpoint_kind TEXT,
    server_key TEXT,
    server_name TEXT,
    build INTEGER,
    source TEXT NOT NULL CHECK (source IN ('live','log'))
);
CREATE INDEX IF NOT EXISTS connections_at ON connections(connected_at);
CREATE TABLE IF NOT EXISTS log_imports(
    file TEXT PRIMARY KEY,
    imported_at INTEGER NOT NULL,
    added INTEGER NOT NULL
);
"#;

#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("sqlite: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
}

pub type DbResult<T> = Result<T, DbError>;

pub struct Db {
    conn: Connection,
}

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
        conn.busy_timeout(std::time::Duration::from_secs(3))?;
        let v: i32 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if v < SCHEMA_VERSION {
            conn.execute_batch(SCHEMA)?;
            conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        }
        Ok(Db { conn })
    }

    // ---------- servers ----------

    pub fn upsert_server(&self, s: &Server, now: i64) -> DbResult<()> {
        let json = serde_json::to_string(s)?;
        let kind = s
            .endpoint
            .as_ref()
            .and_then(|e| serde_json::to_value(e.kind).ok())
            .and_then(|v| v.as_str().map(str::to_string));
        self.conn.execute(
            "INSERT INTO servers(key,name_plain,data_json,endpoint,endpoint_kind,country,asn,framework,pure_level,enforce_build,updated_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)
             ON CONFLICT(key) DO UPDATE SET name_plain=excluded.name_plain, data_json=excluded.data_json, endpoint=excluded.endpoint,
               endpoint_kind=excluded.endpoint_kind, country=excluded.country, asn=excluded.asn, framework=excluded.framework,
               pure_level=excluded.pure_level, enforce_build=excluded.enforce_build, updated_at=excluded.updated_at",
            params![
                s.key,
                s.name_plain,
                json,
                s.endpoint.as_ref().map(|e| e.address.clone()),
                kind,
                s.country,
                s.endpoint.as_ref().and_then(|e| e.asn.clone()),
                s.framework.as_str(),
                s.pure_level,
                s.enforce_build,
                now
            ],
        )?;
        Ok(())
    }

    pub fn load_server(&self, key: &str) -> DbResult<Option<Server>> {
        let json: Option<String> = self.conn.query_row("SELECT data_json FROM servers WHERE key=?1", [key], |r| r.get(0)).optional()?;
        Ok(match json {
            Some(j) => serde_json::from_str(&j).ok(),
            None => None,
        })
    }

    /// Every stored server (favorites and servers opened or joined before).
    pub fn load_servers(&self) -> DbResult<HashMap<String, Server>> {
        let mut st = self.conn.prepare("SELECT key, data_json FROM servers")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut out = HashMap::new();
        for row in rows {
            let (k, j) = row?;
            if let Ok(s) = serde_json::from_str::<Server>(&j) {
                out.insert(k, s);
            }
        }
        Ok(out)
    }

    // ---------- favorites ----------

    pub fn favorites(&self) -> DbResult<Vec<FavoriteView>> {
        let mut st = self.conn.prepare("SELECT key, position, profile_id, added_at FROM favorites ORDER BY position, added_at")?;
        let rows = st.query_map([], |r| {
            Ok(FavoriteView { server_key: r.get(0)?, position: r.get(1)?, profile_id: r.get(2)?, added_at: iso(r.get(3)?) })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn is_favorite(&self, key: &str) -> DbResult<bool> {
        Ok(self.conn.query_row("SELECT 1 FROM favorites WHERE key=?1", [key], |_| Ok(())).optional()?.is_some())
    }

    pub fn favorite_profile(&self, key: &str) -> DbResult<Option<String>> {
        Ok(self.conn.query_row("SELECT profile_id FROM favorites WHERE key=?1", [key], |r| r.get(0)).optional()?.flatten())
    }

    pub fn favorite_add(&self, key: &str, now: i64) -> DbResult<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO favorites(key, position, profile_id, added_at)
             VALUES(?1, COALESCE((SELECT MAX(position) + 1 FROM favorites), 0), NULL, ?2)",
            params![key, now],
        )?;
        Ok(())
    }

    pub fn favorite_remove(&mut self, key: &str) -> DbResult<()> {
        self.conn.execute("DELETE FROM favorites WHERE key=?1", [key])?;
        let keys: Vec<String> = self.favorites()?.into_iter().map(|f| f.server_key).collect();
        self.reorder(&keys)
    }

    /// New order; favorites not listed keep their relative order after the listed ones.
    pub fn favorite_reorder(&mut self, keys: &[String]) -> DbResult<()> {
        let current: Vec<String> = self.favorites()?.into_iter().map(|f| f.server_key).collect();
        let mut order: Vec<String> = keys.iter().filter(|k| current.contains(k)).cloned().collect();
        order.dedup();
        for k in current {
            if !order.contains(&k) {
                order.push(k);
            }
        }
        self.reorder(&order)
    }

    fn reorder(&mut self, keys: &[String]) -> DbResult<()> {
        let tx = self.conn.transaction()?;
        for (i, k) in keys.iter().enumerate() {
            tx.execute("UPDATE favorites SET position=?1 WHERE key=?2", params![i as i64, k])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn favorite_set_profile(&self, key: &str, profile_id: Option<&str>) -> DbResult<()> {
        self.conn.execute("UPDATE favorites SET profile_id=?1 WHERE key=?2", params![profile_id, key])?;
        Ok(())
    }

    // ---------- samples / history ----------

    pub fn add_sample(&self, key: &str, at: i64, clients: u32, ping_ms: Option<u32>) -> DbResult<()> {
        self.conn.execute("INSERT INTO server_samples(key, at, clients, ping_ms) VALUES(?1,?2,?3,?4)", params![key, at, clients, ping_ms])?;
        Ok(())
    }

    pub fn samples(&self, key: &str, since: i64) -> DbResult<Vec<Sample>> {
        let mut st = self.conn.prepare("SELECT at, clients, ping_ms FROM server_samples WHERE key=?1 AND at>=?2 ORDER BY at")?;
        let rows = st.query_map(params![key, since], |r| Ok(Sample { at: r.get(0)?, clients: r.get(1)?, ping_ms: r.get(2)? }))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Samples older than 7 days → one average row per server and hour; older than 90 days → deleted.
    /// Returns (rows averaged away, rows deleted).
    pub fn compact_samples(&mut self, now: i64) -> DbResult<(usize, usize)> {
        let tx = self.conn.transaction()?;
        let deleted = tx.execute("DELETE FROM server_samples WHERE at < ?1", [now - MAX_KEEP_MS])?;
        let cutoff = now - RAW_KEEP_MS;
        // Only hours that still hold more than one row (or an unaligned one) need averaging.
        tx.execute_batch("DROP TABLE IF EXISTS temp.hourly")?;
        tx.execute(
            "CREATE TEMP TABLE hourly AS
               SELECT key, (at / 3600000) * 3600000 AS hour, CAST(ROUND(AVG(clients)) AS INTEGER) AS clients,
                      CAST(ROUND(AVG(ping_ms)) AS INTEGER) AS ping_ms, COUNT(*) AS n, MIN(at) AS first_at
               FROM server_samples WHERE at < ?1 GROUP BY key, hour
               HAVING n > 1 OR first_at <> hour",
            [cutoff],
        )?;
        let merged = tx.execute(
            "DELETE FROM server_samples WHERE at < ?1 AND EXISTS
               (SELECT 1 FROM temp.hourly h WHERE h.key = server_samples.key AND h.hour = (server_samples.at / 3600000) * 3600000)",
            [cutoff],
        )?;
        let inserted = tx.execute("INSERT INTO server_samples(key, at, clients, ping_ms) SELECT key, hour, clients, ping_ms FROM temp.hourly", [])?;
        tx.execute_batch("DROP TABLE temp.hourly")?;
        tx.commit()?;
        Ok((merged.saturating_sub(inserted), deleted))
    }

    // ---------- changes ----------

    pub fn add_changes(&mut self, changes: &[ServerChange]) -> DbResult<()> {
        let tx = self.conn.transaction()?;
        for c in changes {
            tx.execute("INSERT INTO server_changes(key, at, field, old, new) VALUES(?1,?2,?3,?4,?5)", params![c.key, c.at, c.field, c.old, c.new])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn changes(&self, key: &str, limit: u32) -> DbResult<Vec<ServerChange>> {
        let mut st = self.conn.prepare("SELECT key, at, field, old, new FROM server_changes WHERE key=?1 ORDER BY at DESC, rowid DESC LIMIT ?2")?;
        let rows = st.query_map(params![key, limit], |r| Ok(ServerChange { key: r.get(0)?, at: r.get(1)?, field: r.get(2)?, old: r.get(3)?, new: r.get(4)? }))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    // ---------- known endpoints ----------

    /// `source`: `api` | `log`.
    pub fn touch_endpoint(&self, key: &str, endpoint: &str, source: &str, now: i64) -> DbResult<()> {
        self.conn.execute(
            "INSERT INTO known_endpoints(key, endpoint, source, first_seen, last_seen) VALUES(?1,?2,?3,?4,?4)
             ON CONFLICT(key, endpoint, source) DO UPDATE SET last_seen=excluded.last_seen",
            params![key, endpoint, source, now],
        )?;
        Ok(())
    }

    pub fn known_endpoints(&self, key: &str) -> DbResult<Vec<KnownEndpoint>> {
        let mut st = self.conn.prepare("SELECT endpoint, source, first_seen, last_seen FROM known_endpoints WHERE key=?1 ORDER BY last_seen DESC")?;
        let rows = st.query_map([key], |r| Ok(KnownEndpoint { endpoint: r.get(0)?, source: r.get(1)?, first_seen: r.get(2)?, last_seen: r.get(3)? }))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Last address this client connected to for `key` (layer 3, "saved").
    pub fn last_log_endpoint(&self, key: &str) -> DbResult<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT endpoint FROM known_endpoints WHERE key=?1 AND source='log' ORDER BY last_seen DESC LIMIT 1", [key], |r| r.get(0))
            .optional()?)
    }

    /// Server last connected to at `endpoint` (to name a log connection without a listed match).
    pub fn key_for_log_endpoint(&self, endpoint: &str) -> DbResult<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT key FROM known_endpoints WHERE endpoint=?1 ORDER BY last_seen DESC LIMIT 1", [endpoint], |r| r.get(0))
            .optional()?)
    }

    // ---------- connections ----------

    /// Opens a live row. Returns its id.
    pub fn conn_open(&self, c: &NewConnection<'_>, at: i64) -> DbResult<i64> {
        self.conn.execute(
            "INSERT INTO connections(connected_at, last_seen_at, endpoint, endpoint_kind, server_key, server_name, build, source)
             VALUES(?1, ?1, ?2, ?3, ?4, ?5, ?6, 'live')",
            params![at, c.endpoint, c.endpoint_kind.map(kind_str), c.server_key, c.server_name, c.build],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// The open live row for `endpoint` (a launcher restart re-announces the same connection).
    pub fn conn_open_for(&self, endpoint: &str) -> DbResult<Option<i64>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id FROM connections WHERE disconnected_at IS NULL AND endpoint = ?1 ORDER BY connected_at DESC LIMIT 1",
                [endpoint],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn conn_close(&self, id: i64, at: i64, reason: Option<&str>) -> DbResult<()> {
        self.conn.execute(
            "UPDATE connections SET disconnected_at = MAX(connected_at, ?2), last_seen_at = MAX(last_seen_at, ?2), reason = ?3
             WHERE id = ?1 AND disconnected_at IS NULL",
            params![id, at, reason],
        )?;
        Ok(())
    }

    /// Closes every open row except `keep` where it was last seen (reason `lost`). Returns how many.
    pub fn conn_close_stale(&self, keep: Option<i64>) -> DbResult<usize> {
        Ok(self.conn.execute(
            "UPDATE connections SET disconnected_at = last_seen_at, reason = 'lost' WHERE disconnected_at IS NULL AND id IS NOT ?1",
            params![keep],
        )?)
    }

    pub fn conn_touch(&self, id: i64, at: i64) -> DbResult<()> {
        self.conn.execute("UPDATE connections SET last_seen_at = MAX(last_seen_at, ?2) WHERE id = ?1", params![id, at])?;
        Ok(())
    }

    pub fn conn_set_server(&self, id: i64, key: &str, name: Option<&str>) -> DbResult<()> {
        self.conn.execute(
            "UPDATE connections SET server_key = ?2, server_name = COALESCE(?3, server_name) WHERE id = ?1",
            params![id, key, name],
        )?;
        Ok(())
    }

    /// Stores a stay read from a log unless a stored row already overlaps it. Returns `true` when added.
    pub fn conn_insert_log(&self, c: &NewConnection<'_>, connected_at: i64, disconnected_at: i64, reason: Option<&str>) -> DbResult<bool> {
        let overlaps: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM connections WHERE connected_at <= ?2 AND COALESCE(disconnected_at, last_seen_at) >= ?1)",
            params![connected_at, disconnected_at],
            |r| r.get(0),
        )?;
        if overlaps {
            return Ok(false);
        }
        self.conn.execute(
            "INSERT INTO connections(connected_at, disconnected_at, last_seen_at, reason, endpoint, endpoint_kind, server_key, server_name, build, source)
             VALUES(?1, ?2, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'log')",
            params![connected_at, disconnected_at, reason, c.endpoint, c.endpoint_kind.map(kind_str), c.server_key, c.server_name, c.build],
        )?;
        Ok(true)
    }

    pub fn log_imported(&self, file: &str) -> DbResult<bool> {
        Ok(self.conn.query_row("SELECT EXISTS(SELECT 1 FROM log_imports WHERE file = ?1)", [file], |r| r.get(0))?)
    }

    pub fn mark_log_imported(&self, file: &str, added: u32, now: i64) -> DbResult<()> {
        self.conn.execute(
            "INSERT INTO log_imports(file, imported_at, added) VALUES(?1, ?2, ?3) ON CONFLICT(file) DO NOTHING",
            params![file, now, added],
        )?;
        Ok(())
    }

    /// Stays overlapping `[since, until]`, oldest first. `live` = the row of the connection that is
    /// live right now (reported open); any other open row is reported ended at its heartbeat.
    pub fn connections(&self, since: i64, until: i64, live: Option<i64>) -> DbResult<Vec<ConnectionRecord>> {
        let mut st = self.conn.prepare(
            "SELECT id, connected_at, disconnected_at, last_seen_at, reason, endpoint, endpoint_kind, server_key, server_name, build, source
             FROM connections WHERE connected_at <= ?2 AND (id IS ?3 OR COALESCE(disconnected_at, last_seen_at) >= ?1)
             ORDER BY connected_at, id",
        )?;
        let rows = st.query_map(params![since, until, live], |r| {
            let id: i64 = r.get(0)?;
            let open = r.get::<_, Option<i64>>(2)?.is_none();
            let lost = open && Some(id) != live;
            let kind: Option<String> = r.get(6)?;
            let source: String = r.get(10)?;
            Ok(ConnectionRecord {
                id,
                connected_at: r.get(1)?,
                disconnected_at: if lost { Some(r.get(3)?) } else { r.get(2)? },
                reason: if lost { Some("lost".into()) } else { r.get(4)? },
                endpoint: r.get(5)?,
                endpoint_kind: kind.and_then(|k| serde_json::from_value(serde_json::Value::String(k)).ok()),
                server_key: r.get(7)?,
                server_name: r.get(8)?,
                build: r.get(9)?,
                source: if source == "log" { ConnectionSource::Log } else { ConnectionSource::Live },
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }
}

/// Columns of a new `connections` row.
#[derive(Debug, Clone, Copy, Default)]
pub struct NewConnection<'a> {
    pub endpoint: Option<&'a str>,
    pub endpoint_kind: Option<EndpointKind>,
    pub server_key: Option<&'a str>,
    pub server_name: Option<&'a str>,
    pub build: Option<u32>,
}

fn kind_str(k: EndpointKind) -> &'static str {
    match k {
        EndpointKind::Direct => "direct",
        EndpointKind::Relay => "relay",
        EndpointKind::CdnProxy => "cdn_proxy",
        EndpointKind::Private => "private",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favorites_order_and_profiles() {
        let mut db = Db::open_in_memory().unwrap();
        for (i, k) in ["a", "b", "c", "d"].iter().enumerate() {
            db.favorite_add(k, i as i64).unwrap();
        }
        db.favorite_add("a", 99).unwrap(); // duplicate ignored
        let keys = |db: &Db| db.favorites().unwrap().into_iter().map(|f| f.server_key).collect::<Vec<_>>();
        assert_eq!(keys(&db), ["a", "b", "c", "d"]);
        db.favorite_reorder(&["c".into(), "a".into(), "zz".into()]).unwrap();
        assert_eq!(keys(&db), ["c", "a", "b", "d"]);
        db.favorite_remove("a").unwrap();
        assert_eq!(keys(&db), ["c", "b", "d"]);
        assert_eq!(db.favorites().unwrap().iter().map(|f| f.position).collect::<Vec<_>>(), [0, 1, 2]);
        db.favorite_set_profile("b", Some("cinematic")).unwrap();
        assert_eq!(db.favorite_profile("b").unwrap().as_deref(), Some("cinematic"));
        assert!(db.is_favorite("d").unwrap());
        assert!(!db.is_favorite("a").unwrap());
        assert!(db.favorites().unwrap()[0].added_at.ends_with('Z'));
    }

    #[test]
    fn connections_live_lost_and_log_rows() {
        let db = Db::open_in_memory().unwrap();
        let ep = NewConnection { endpoint: Some("203.0.113.10:30120"), endpoint_kind: Some(EndpointKind::Direct), server_key: Some("abc123"), server_name: Some("Demo RP"), build: Some(3258) };
        // A stay the launcher lost (killed while connected): open row with a heartbeat.
        let lost = db.conn_open(&ep, 1_000).unwrap();
        db.conn_touch(lost, 5_000).unwrap();
        // The live one.
        let live = db.conn_open(&NewConnection { endpoint: Some("cfx.re/join/zzz"), ..Default::default() }, 10_000).unwrap();
        assert_eq!(db.conn_open_for("cfx.re/join/zzz").unwrap(), Some(live));
        let rows = db.connections(0, 20_000, Some(live)).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].disconnected_at, rows[0].reason.as_deref()), (Some(5_000), Some("lost")));
        assert_eq!(rows[0].endpoint_kind, Some(EndpointKind::Direct));
        assert_eq!((rows[1].disconnected_at, rows[1].source), (None, ConnectionSource::Live));
        // Log rows overlapping stored ones are skipped; others are added once.
        assert!(!db.conn_insert_log(&ep, 4_000, 6_000, None).unwrap());
        assert!(db.conn_insert_log(&ep, 6_000, 8_000, Some("log_end")).unwrap());
        assert!(!db.conn_insert_log(&ep, 6_500, 7_000, None).unwrap());
        // Closing stale rows keeps the live one open; closing the live one ends it.
        assert_eq!(db.conn_close_stale(Some(live)).unwrap(), 1);
        db.conn_close(live, 15_000, Some("game_exited")).unwrap();
        let rows = db.connections(0, i64::MAX, None).unwrap();
        assert_eq!(rows.iter().map(|r| (r.connected_at, r.disconnected_at)).collect::<Vec<_>>(), [(1_000, Some(5_000)), (6_000, Some(8_000)), (10_000, Some(15_000))]);
        assert_eq!(rows[1].source, ConnectionSource::Log);
        // Window filter.
        assert_eq!(db.connections(9_000, 9_500, None).unwrap().len(), 0);
        assert_eq!(db.connections(7_000, 7_000, None).unwrap().len(), 1);
        assert!(!db.log_imported("a.log").unwrap());
        db.mark_log_imported("a.log", 1, 0).unwrap();
        assert!(db.log_imported("a.log").unwrap());
    }

    #[test]
    fn samples_are_averaged_after_7_days_and_dropped_after_90() {
        let mut db = Db::open_in_memory().unwrap();
        let now = 200 * DAY_MS;
        let old_hour = now - 10 * DAY_MS; // aligned to the hour (DAY_MS multiple)
        // 12 samples every 5 min inside one old hour: 10,20,…,120 players → avg 65
        for i in 0..12 {
            db.add_sample("k", old_hour + i * 300_000, (i as u32 + 1) * 10, Some(40)).unwrap();
        }
        db.add_sample("k", now - 100 * DAY_MS, 5, None).unwrap(); // > 90 days
        db.add_sample("k", now - DAY_MS, 77, Some(30)).unwrap(); // recent stays raw
        db.add_sample("k", now - DAY_MS + 300_000, 78, Some(31)).unwrap();
        let (merged, deleted) = db.compact_samples(now).unwrap();
        assert_eq!(deleted, 1);
        assert_eq!(merged, 11);
        let s = db.samples("k", 0).unwrap();
        assert_eq!(s.len(), 3);
        assert_eq!((s[0].at, s[0].clients, s[0].ping_ms), (old_hour, 65, Some(40)));
        assert_eq!(s[1].clients, 77);
        // idempotent
        assert_eq!(db.compact_samples(now).unwrap(), (0, 0));
        assert_eq!(db.samples("k", 0).unwrap().len(), 3);
    }

    #[test]
    fn endpoints_and_changes() {
        let mut db = Db::open_in_memory().unwrap();
        db.touch_endpoint("k", "203.0.113.10:30120", "log", 1).unwrap();
        db.touch_endpoint("k", "203.0.113.10:30120", "log", 5).unwrap();
        db.touch_endpoint("k", "https://relay.users.cfx.re/", "api", 3).unwrap();
        let eps = db.known_endpoints("k").unwrap();
        assert_eq!(eps.len(), 2);
        assert_eq!((eps[0].first_seen, eps[0].last_seen), (1, 5));
        assert_eq!(db.last_log_endpoint("k").unwrap().as_deref(), Some("203.0.113.10:30120"));
        assert_eq!(db.key_for_log_endpoint("203.0.113.10:30120").unwrap().as_deref(), Some("k"));
        db.add_changes(&[
            ServerChange { key: "k".into(), at: 1, field: "enforce_build".into(), old: Some("3095".into()), new: Some("3258".into()) },
            ServerChange { key: "k".into(), at: 2, field: "pure_level".into(), old: Some("0".into()), new: Some("1".into()) },
        ])
        .unwrap();
        let ch = db.changes("k", 10).unwrap();
        assert_eq!(ch[0].field, "pure_level", "newest first");
        assert_eq!(ch.len(), 2);
    }
}
