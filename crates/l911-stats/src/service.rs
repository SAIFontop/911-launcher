//! The stats service: owns `stats.db` and the [`Recorder`], answers the commands.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use l911_core::events::CoreEvent;
use l911_core::ErrorPayload;

use crate::aggregate::{self, SummaryInput};
use crate::db::Db;
use crate::export::{self, ExportDoc};
use crate::model::{
    Bucket, BuildAgg, ClearReport, ConnectionImport, ConnectionImportReport, CrashImport, CrashesBreakdown, EventFilter, EventsPage, ExportFormat, ExportResult, ImportReport, PageReq, PerfPoint, Period,
    ServerAgg, Session, StatsRange, StatsStatus, Summary, Window,
};
use crate::recorder::Recorder;

#[derive(Debug, thiserror::Error)]
pub enum StatsError {
    #[error("stats database: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("export: {0}")]
    Export(String),
}

impl From<StatsError> for ErrorPayload {
    fn from(e: StatsError) -> Self {
        let code = match e {
            StatsError::Db(_) => "stats.db",
            StatsError::Export(_) => "stats.export",
        };
        ErrorPayload::new(code, Some(e.to_string()))
    }
}

pub type StatsResult<T> = Result<T, StatsError>;

struct Inner {
    db: Db,
    rec: Recorder,
}

pub struct StatsService {
    inner: Mutex<Inner>,
    pub exports_dir: PathBuf,
    recording: AtomicBool,
    /// Called when sessions or crashes changed (the plugin emits `stats://updated`).
    on_change: Box<dyn Fn() + Send + Sync>,
    /// Local-time offset (ms) at an instant; injectable for tests.
    tz: Box<dyn Fn(i64) -> i64 + Send + Sync>,
}

impl StatsService {
    pub fn new(db: Db, exports_dir: PathBuf, on_change: Box<dyn Fn() + Send + Sync>, now: i64) -> StatsResult<Self> {
        let rec = Recorder::load(&db, now)?;
        Ok(StatsService {
            inner: Mutex::new(Inner { db, rec }),
            exports_dir,
            recording: AtomicBool::new(false),
            on_change,
            tz: Box::new(aggregate::local_offset_ms),
        })
    }

    /// Fixed UTC offset instead of the machine's time zone (tests, demo data).
    pub fn with_fixed_offset(mut self, offset_ms: i64) -> Self {
        self.tz = Box::new(move |_| offset_ms);
        self
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        // A panic while holding the lock leaves plain data behind; keep serving.
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set_recording(&self, on: bool) {
        self.recording.store(on, Ordering::Relaxed);
    }

    pub fn on_event(&self, ev: &CoreEvent, now: i64) {
        let changed = {
            let mut g = self.lock();
            let Inner { db, rec } = &mut *g;
            match rec.apply(db, ev, now) {
                Ok(c) => c,
                Err(e) => {
                    tracing::warn!(error = %e, kind = ev.kind(), "stats: event not recorded");
                    false
                }
            }
        };
        if changed {
            (self.on_change)();
        }
    }

    pub fn tick(&self, now: i64) {
        let mut g = self.lock();
        let Inner { db, rec } = &mut *g;
        if let Err(e) = rec.tick(db, now) {
            tracing::warn!(error = %e, "stats: heartbeat failed");
        }
    }

    pub fn is_recovering(&self) -> bool {
        self.lock().rec.is_recovering()
    }

    pub fn recover_check(&self, game_pid: Option<u32>) {
        let changed = {
            let mut g = self.lock();
            let Inner { db, rec } = &mut *g;
            rec.recover_check(db, game_pid).unwrap_or_else(|e| {
                tracing::warn!(error = %e, "stats: recovery check failed");
                false
            })
        };
        if changed {
            (self.on_change)();
        }
    }

    fn live(inner: &Inner, now: i64) -> StatsResult<Option<Session>> {
        if inner.rec.is_recovering() {
            return Ok(None);
        }
        Ok(match inner.rec.live_session() {
            Some(id) => inner.db.session(id, now)?.map(|s| s.session),
            None => None,
        })
    }

    pub fn status(&self, now: i64) -> StatsResult<StatsStatus> {
        let g = self.lock();
        let (sessions, events, crashes, imported) = g.db.counts()?;
        Ok(StatsStatus {
            recording: self.recording.load(Ordering::Relaxed),
            live: Self::live(&g, now)?,
            sessions,
            events,
            crashes,
            imported_crashes: imported,
            first_at: g.db.first_session_at()?,
        })
    }

    pub fn summary(&self, range: StatsRange, now: i64) -> StatsResult<Summary> {
        let g = self.lock();
        let w = range.window(now);
        let sessions = g.db.sessions_in(w, now)?;
        let prev = match range.previous(now) {
            Some(pw) => g.db.sessions_in(pw, now)?,
            None => Vec::new(),
        };
        let crashes = g.db.crashes_in(w)?;
        let all = Window::all(now);
        let all_sessions = if range == StatsRange::All { sessions.clone() } else { g.db.sessions_in(all, now)? };
        let all_crashes = if range == StatsRange::All { crashes.clone() } else { g.db.crashes_in(all)? };
        let live = Self::live(&g, now)?;
        Ok(aggregate::summary(SummaryInput {
            range,
            now,
            sessions: &sessions,
            prev_sessions: &prev,
            crashes: &crashes,
            all_sessions: &all_sessions,
            all_crashes: &all_crashes,
            live,
        }))
    }

    /// Sessions of the window, newest first.
    pub fn sessions(&self, range: StatsRange, now: i64) -> StatsResult<Vec<Session>> {
        let mut v = self.lock().db.sessions_in(range.window(now), now)?;
        v.reverse();
        Ok(v)
    }

    pub fn by_server(&self, range: StatsRange, now: i64) -> StatsResult<Vec<ServerAgg>> {
        let g = self.lock();
        let w = range.window(now);
        Ok(aggregate::by_server(&g.db.sessions_in(w, now)?, &g.db.crashes_in(w)?, &w, now))
    }

    pub fn by_build(&self, range: StatsRange, now: i64) -> StatsResult<Vec<BuildAgg>> {
        let g = self.lock();
        let w = range.window(now);
        Ok(aggregate::by_build(&g.db.sessions_in(w, now)?, &g.db.crashes_in(w)?, &w, now))
    }

    pub fn by_period(&self, range: StatsRange, bucket: Bucket, now: i64) -> StatsResult<Period> {
        let g = self.lock();
        let w = range.window(now);
        Ok(aggregate::by_period(&g.db.sessions_in(w, now)?, &g.db.crashes_in(w)?, &w, now, bucket, &*self.tz))
    }

    pub fn crashes_breakdown(&self, range: StatsRange, now: i64) -> StatsResult<CrashesBreakdown> {
        let g = self.lock();
        let w = range.window(now);
        Ok(aggregate::crashes_breakdown(&g.db.sessions_in(w, now)?, &g.db.crashes_in(w)?))
    }

    pub fn perf_trend(&self, range: StatsRange, now: i64) -> StatsResult<Vec<PerfPoint>> {
        Ok(aggregate::perf_trend(&self.lock().db.sessions_in(range.window(now), now)?))
    }

    pub fn events(&self, filter: &EventFilter, page: PageReq) -> StatsResult<EventsPage> {
        Ok(self.lock().db.events(filter, page)?)
    }

    pub fn import_crashes(&self, items: &[CrashImport], now: i64) -> StatsResult<ImportReport> {
        let rep = {
            let mut g = self.lock();
            let Inner { db, rec } = &mut *g;
            rec.import_crashes(db, items, now)?
        };
        if rep.added > 0 || rep.updated > 0 {
            (self.on_change)();
        }
        Ok(rep)
    }

    pub fn import_connections(&self, items: &[ConnectionImport], now: i64) -> StatsResult<ConnectionImportReport> {
        let rep = {
            let mut g = self.lock();
            let Inner { db, rec } = &mut *g;
            rec.import_connections(db, items, now)?
        };
        if rep.added > 0 {
            (self.on_change)();
        }
        Ok(rep)
    }

    pub fn clear(&self, now: i64) -> StatsResult<ClearReport> {
        let rep = {
            let mut g = self.lock();
            let Inner { db, rec } = &mut *g;
            let rep = db.clear()?;
            rec.after_clear(db, now)?;
            rep
        };
        tracing::info!(sessions = rep.sessions, events = rep.events, crashes = rep.crashes, "stats: cleared by the user");
        (self.on_change)();
        Ok(rep)
    }

    /// Serialised export contents (also used by tests).
    pub fn export_bytes(&self, format: ExportFormat, range: StatsRange, now: i64) -> StatsResult<(Vec<u8>, u32)> {
        let mut sessions = self.sessions(range, now)?;
        sessions.reverse(); // oldest first in files
        let n = sessions.len() as u32;
        let bytes = match format {
            ExportFormat::Csv => export::sessions_csv(&sessions).into_bytes(),
            ExportFormat::Json => {
                let summary = self.summary(range, now)?;
                let by_server = self.by_server(range, now)?;
                let by_build = self.by_build(range, now)?;
                let crashes = self.lock().db.crashes_in(range.window(now))?;
                let doc = ExportDoc { app: "911 Launcher", generated_at: now, range, summary: &summary, sessions: &sessions, by_server: &by_server, by_build: &by_build, crashes: &crashes };
                serde_json::to_vec_pretty(&doc).map_err(|e| StatsError::Export(e.to_string()))?
            }
        };
        Ok((bytes, n))
    }

    pub fn export(&self, format: ExportFormat, range: StatsRange, now: i64) -> StatsResult<ExportResult> {
        let (bytes, sessions) = self.export_bytes(format, range, now)?;
        let path = export::write(&self.exports_dir, &export::file_name(format, range, now), &bytes).map_err(|e| StatsError::Export(e.to_string()))?;
        Ok(ExportResult { path: path.to_string_lossy().to_string(), bytes: bytes.len() as f64, sessions })
    }
}
