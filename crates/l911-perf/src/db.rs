//! `perf.db` (SYSTEM.md 2.6 "الجداول"): `benchmarks`, `tweaks_log`, plus `vram_samples` for the
//! VRAM learning (estimate vs real NVML reading).

use std::path::Path;
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::error::PerfResult;
use crate::stats::FrameStats;

const MIGRATIONS: &[&str] = &[
    // v1
    "CREATE TABLE benchmarks(
        id INTEGER PRIMARY KEY,
        at INTEGER NOT NULL,
        label TEXT NOT NULL,
        server_key TEXT,
        profile_id TEXT,
        avg_fps REAL NOT NULL,
        low1 REAL NOT NULL,
        low01 REAL NOT NULL,
        frametime_p99 REAL NOT NULL,
        samples_json TEXT NOT NULL
    );
    CREATE TABLE tweaks_log(
        id INTEGER PRIMARY KEY,
        at INTEGER NOT NULL,
        tweak_id TEXT NOT NULL,
        applied INTEGER NOT NULL,
        before_json TEXT NOT NULL,
        after_json TEXT NOT NULL,
        benchmark_before INTEGER REFERENCES benchmarks(id),
        benchmark_after INTEGER REFERENCES benchmarks(id),
        kept INTEGER
    );
    CREATE INDEX tweaks_log_tweak ON tweaks_log(tweak_id, id);
    CREATE TABLE vram_samples(
        id INTEGER PRIMARY KEY,
        at INTEGER NOT NULL,
        estimate_mb INTEGER NOT NULL,
        observed_mb INTEGER NOT NULL
    );",
];

/// Everything stored in `samples_json` besides the summary columns.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct BenchmarkSamples {
    /// Per-second FPS of the run (x = second).
    pub fps: Vec<f32>,
    /// Per-second average frame time, ms.
    pub frametime_ms: Vec<f32>,
    pub stats: FrameStats,
    pub duration_s: u32,
    /// Scene / spot the user named (fair comparison key).
    pub scene: String,
    pub gpu_temp_max: Option<f32>,
    pub vram_max_mb: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct BenchmarkRow {
    pub id: i64,
    pub at: i64,
    pub label: String,
    pub server_key: Option<String>,
    pub profile_id: Option<String>,
    pub avg_fps: f32,
    pub low1: f32,
    pub low01: f32,
    pub frametime_p99: f32,
    pub samples: BenchmarkSamples,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct TweakLogRow {
    pub id: i64,
    pub at: i64,
    pub tweak_id: String,
    pub applied: bool,
    pub before: serde_json::Value,
    pub after: serde_json::Value,
    pub benchmark_before: Option<i64>,
    pub benchmark_after: Option<i64>,
    pub kept: Option<bool>,
}

pub struct PerfDb {
    conn: Mutex<Connection>,
}

impl PerfDb {
    pub fn open(path: &Path) -> PerfResult<PerfDb> {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> PerfResult<PerfDb> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> PerfResult<PerfDb> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        for (i, m) in MIGRATIONS.iter().enumerate().skip(version as usize) {
            conn.execute_batch(&format!("BEGIN; {m}; PRAGMA user_version = {}; COMMIT;", i + 1))?;
        }
        Ok(PerfDb { conn: Mutex::new(conn) })
    }

    fn c(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().expect("perf db")
    }

    pub fn insert_benchmark(&self, at: i64, label: &str, server_key: Option<&str>, profile_id: Option<&str>, s: &BenchmarkSamples) -> PerfResult<i64> {
        let c = self.c();
        c.execute(
            "INSERT INTO benchmarks(at,label,server_key,profile_id,avg_fps,low1,low01,frametime_p99,samples_json) VALUES(?,?,?,?,?,?,?,?,?)",
            params![at, label, server_key, profile_id, s.stats.avg_fps, s.stats.low1, s.stats.low01, s.stats.frametime_p99_ms, serde_json::to_string(s).unwrap_or_default()],
        )?;
        Ok(c.last_insert_rowid())
    }

    fn bench_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<BenchmarkRow> {
        let json: String = r.get(9)?;
        Ok(BenchmarkRow {
            id: r.get(0)?,
            at: r.get(1)?,
            label: r.get(2)?,
            server_key: r.get(3)?,
            profile_id: r.get(4)?,
            avg_fps: r.get(5)?,
            low1: r.get(6)?,
            low01: r.get(7)?,
            frametime_p99: r.get(8)?,
            samples: serde_json::from_str(&json).unwrap_or_default(),
        })
    }

    const BENCH_COLS: &'static str = "id,at,label,server_key,profile_id,avg_fps,low1,low01,frametime_p99,samples_json";

    pub fn benchmark(&self, id: i64) -> PerfResult<Option<BenchmarkRow>> {
        Ok(self
            .c()
            .query_row(&format!("SELECT {} FROM benchmarks WHERE id=?", Self::BENCH_COLS), [id], Self::bench_from_row)
            .optional()?)
    }

    pub fn benchmarks(&self, limit: u32) -> PerfResult<Vec<BenchmarkRow>> {
        let c = self.c();
        let mut st = c.prepare(&format!("SELECT {} FROM benchmarks ORDER BY id DESC LIMIT ?", Self::BENCH_COLS))?;
        let rows = st.query_map([limit], Self::bench_from_row)?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn log_tweak(&self, at: i64, tweak_id: &str, applied: bool, before: &serde_json::Value, after: &serde_json::Value, benchmark_before: Option<i64>) -> PerfResult<i64> {
        let c = self.c();
        c.execute(
            "INSERT INTO tweaks_log(at,tweak_id,applied,before_json,after_json,benchmark_before) VALUES(?,?,?,?,?,?)",
            params![at, tweak_id, applied, before.to_string(), after.to_string(), benchmark_before],
        )?;
        Ok(c.last_insert_rowid())
    }

    fn log_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<TweakLogRow> {
        let b: String = r.get(4)?;
        let a: String = r.get(5)?;
        Ok(TweakLogRow {
            id: r.get(0)?,
            at: r.get(1)?,
            tweak_id: r.get(2)?,
            applied: r.get(3)?,
            before: serde_json::from_str(&b).unwrap_or_default(),
            after: serde_json::from_str(&a).unwrap_or_default(),
            benchmark_before: r.get(6)?,
            benchmark_after: r.get(7)?,
            kept: r.get(8)?,
        })
    }

    /// The apply row that is still in effect for `tweak_id` (last row is an apply).
    pub fn open_apply(&self, tweak_id: &str) -> PerfResult<Option<TweakLogRow>> {
        let row = self
            .c()
            .query_row(
                "SELECT id,at,tweak_id,applied,before_json,after_json,benchmark_before,benchmark_after,kept FROM tweaks_log WHERE tweak_id=? ORDER BY id DESC LIMIT 1",
                [tweak_id],
                Self::log_from_row,
            )
            .optional()?;
        Ok(row.filter(|r| r.applied))
    }

    /// Marks the open apply as not kept (it is being reverted).
    pub fn mark_kept(&self, log_id: i64, kept: bool) -> PerfResult<()> {
        self.c().execute("UPDATE tweaks_log SET kept=? WHERE id=?", params![kept, log_id])?;
        Ok(())
    }

    /// Links applies that have no "after" benchmark yet to `bench_id` (the first benchmark after them).
    pub fn attach_benchmark_after(&self, bench_id: i64, bench_at: i64) -> PerfResult<Vec<TweakLogRow>> {
        let c = self.c();
        c.execute(
            "UPDATE tweaks_log SET benchmark_after=? WHERE applied=1 AND benchmark_after IS NULL AND at<=?",
            params![bench_id, bench_at],
        )?;
        let mut st = c.prepare(
            "SELECT id,at,tweak_id,applied,before_json,after_json,benchmark_before,benchmark_after,kept FROM tweaks_log WHERE benchmark_after=?",
        )?;
        let rows = st.query_map([bench_id], Self::log_from_row)?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn tweak_log(&self, limit: u32) -> PerfResult<Vec<TweakLogRow>> {
        let c = self.c();
        let mut st = c.prepare("SELECT id,at,tweak_id,applied,before_json,after_json,benchmark_before,benchmark_after,kept FROM tweaks_log ORDER BY id DESC LIMIT ?")?;
        let rows = st.query_map([limit], Self::log_from_row)?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn add_vram_sample(&self, at: i64, estimate_mb: u32, observed_mb: u32) -> PerfResult<()> {
        self.c().execute("INSERT INTO vram_samples(at,estimate_mb,observed_mb) VALUES(?,?,?)", params![at, estimate_mb, observed_mb])?;
        Ok(())
    }

    /// Last `n` (estimate, observed) pairs.
    pub fn vram_samples(&self, n: u32) -> PerfResult<Vec<(u32, u32)>> {
        let c = self.c();
        let mut st = c.prepare("SELECT estimate_mb, observed_mb FROM vram_samples ORDER BY id DESC LIMIT ?")?;
        let rows = st.query_map([n], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_migrations_are_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("perf.db");
        let db = PerfDb::open(&p).unwrap();
        let s = BenchmarkSamples { fps: vec![60.0, 61.0], scene: "pier".into(), ..Default::default() };
        let id = db.insert_benchmark(10, "before", Some("srv"), None, &s).unwrap();
        let b = db.benchmark(id).unwrap().unwrap();
        assert_eq!(b.samples.scene, "pier");
        assert_eq!(b.server_key.as_deref(), Some("srv"));
        drop(db);
        let db = PerfDb::open(&p).unwrap();
        assert_eq!(db.benchmarks(10).unwrap().len(), 1);

        let l = db.log_tweak(20, "win.game_mode", true, &serde_json::json!({"previous": 0}), &serde_json::json!({"value": 1}), Some(id)).unwrap();
        assert_eq!(db.open_apply("win.game_mode").unwrap().unwrap().id, l);
        let id2 = db.insert_benchmark(30, "after", Some("srv"), None, &s).unwrap();
        let linked = db.attach_benchmark_after(id2, 30).unwrap();
        assert_eq!(linked.len(), 1);
        db.log_tweak(40, "win.game_mode", false, &serde_json::json!({}), &serde_json::json!({}), None).unwrap();
        assert!(db.open_apply("win.game_mode").unwrap().is_none());
        db.add_vram_sample(1, 2000, 2400).unwrap();
        assert_eq!(db.vram_samples(5).unwrap(), vec![(2000, 2400)]);
    }
}
