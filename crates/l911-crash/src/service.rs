//! The crash service: initial scan, `crashes\` watcher, ingest → `crash.db` → `CrashDetected`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use l911_core::events::{Confidence as CoreConfidence, CoreEvent, EventBus};
use notify::{EventKind, RecursiveMode, Watcher};

use crate::analyzer::{self, Analyzer, Sources, ANALYZER_VERSION};
use crate::context::Tracker;
use crate::db::{Db, StoredCrash};
use crate::kb::KnowledgeBase;
use crate::model::{Confidence, CrashReport, CrashStatus, CrashSummary, Pattern};

/// Initial scan window (SYSTEM.md 2.5: last 90 days).
pub const SCAN_DAYS: i64 = 90;
/// A new dump is analysed once its size has not changed for this long.
pub const STABLE_FOR: Duration = Duration::from_secs(2);
const POLL: Duration = Duration::from_millis(250);
const GIVE_UP: Duration = Duration::from_secs(180);
/// FiveM writes `<dump>.gamelog` a couple of seconds after the dump; wait this long for it.
const GAMELOG_WAIT: Duration = Duration::from_secs(10);

/// Timings, shortened in tests.
#[derive(Debug, Clone, Copy)]
pub struct Timing {
    pub stable_for: Duration,
    pub gamelog_wait: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Timing { stable_for: STABLE_FOR, gamelog_wait: GAMELOG_WAIT }
    }
}

#[derive(Debug, Default, Clone)]
struct Flags {
    watching: bool,
    crashes_dir_found: bool,
    initial_scan_done: bool,
}

type UiNotify = Box<dyn Fn(&str) + Send + Sync>;

pub struct CrashService {
    pub db: Mutex<Db>,
    pub tracker: Mutex<Tracker>,
    analyzer: RwLock<Option<Arc<Analyzer>>>,
    kb: KnowledgeBase,
    pub kb_error: Option<String>,
    events: EventBus,
    flags: Mutex<Flags>,
    pub exports_dir: PathBuf,
    pub timing: Timing,
    ui: UiNotify,
    /// Serialises ingestion so two triggers for one file never analyse it twice in parallel.
    ingest_lock: tokio::sync::Mutex<()>,
}

fn to_core(c: Confidence) -> CoreConfidence {
    match c {
        Confidence::Confirmed => CoreConfidence::Confirmed,
        Confidence::Likely => CoreConfidence::Likely,
        Confidence::Unknown => CoreConfidence::Unknown,
    }
}

impl CrashService {
    pub fn new(db: Db, kb: KnowledgeBase, kb_error: Option<String>, events: EventBus, exports_dir: PathBuf, ui: UiNotify) -> Self {
        let tracker = Tracker::load(&db);
        CrashService {
            db: Mutex::new(db),
            tracker: Mutex::new(tracker),
            analyzer: RwLock::new(None),
            kb,
            kb_error,
            events,
            flags: Mutex::new(Flags::default()),
            exports_dir,
            timing: Timing::default(),
            ui,
            ingest_lock: tokio::sync::Mutex::new(()),
        }
    }

    /// Point the service at FiveM's folders (once found by core).
    pub fn set_sources(&self, sources: Sources) {
        self.flags.lock().unwrap().crashes_dir_found = sources.crashes_dir.is_dir();
        *self.analyzer.write().unwrap() = Some(Arc::new(Analyzer::new(self.kb.clone(), sources)));
    }

    pub fn analyzer(&self) -> Option<Arc<Analyzer>> {
        self.analyzer.read().unwrap().clone()
    }

    pub fn status(&self) -> CrashStatus {
        let f = self.flags.lock().unwrap().clone();
        CrashStatus {
            watching: f.watching,
            crashes_dir_found: f.crashes_dir_found,
            initial_scan_done: f.initial_scan_done,
            total: self.db.lock().unwrap().count().unwrap_or(0),
            kb_entries: self.kb.entries.len() as u32,
            kb_error: self.kb_error.clone(),
        }
    }

    pub fn list(&self, since: Option<i64>) -> Result<Vec<CrashSummary>, String> {
        let mut rows = self.db.lock().unwrap().list(since).map_err(|e| e.to_string())?;
        for row in &mut rows {
            if let Some(entry) = row.kb_id.as_deref().and_then(|id| self.kb.entries.iter().find(|e| e.id == id)) {
                row.title_en = entry.text.get("en").map(|t| t.title.clone());
                row.title_ar = entry.text.get("ar").map(|t| t.title.clone());
            }
        }
        Ok(rows)
    }

    pub fn get(&self, id: &str) -> Result<Option<StoredCrash>, String> {
        let mut c = self.db.lock().unwrap().get(id).map_err(|e| e.to_string())?;
        if let Some(c) = c.as_mut() {
            c.report.dump_exists = Path::new(&c.dump_path).is_file();
        }
        Ok(c)
    }

    pub fn patterns(&self) -> Vec<Pattern> {
        let db = self.db.lock().unwrap();
        crate::patterns::detect(&db.crash_factors().unwrap_or_default(), &db.sessions().unwrap_or_default())
    }

    /// Feed one core event into the correlation tracker.
    pub fn on_event(&self, ev: &CoreEvent) {
        let db = self.db.lock().unwrap();
        self.tracker.lock().unwrap().apply(ev, l911_core::now_ms(), Some(&db));
    }

    /// Analyse and store one dump. `live` = found by the watcher while the app runs.
    /// `force` re-analyses even if the same analyser version already stored it.
    pub async fn ingest(&self, path: &Path, live: bool, force: bool) -> Option<CrashReport> {
        let _guard = self.ingest_lock.lock().await;
        let analyzer = self.analyzer()?;
        let key = path.to_string_lossy().to_string();
        if !force && self.db.lock().unwrap().has_dump(&key, ANALYZER_VERSION).unwrap_or(false) {
            return None;
        }
        let id = analyzer::crash_id(path);
        // Keep the live context a crash got when it was first seen.
        let previous = self.db.lock().unwrap().get(&id).ok().flatten();
        let at_guess = std::fs::metadata(path).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64).unwrap_or_else(l911_core::now_ms);
        let context = match &previous {
            Some(p) if p.report.context.source == "live" => p.report.context.clone(),
            _ => self.tracker.lock().unwrap().context_for(at_guess, live),
        };
        let patterns = self.patterns();
        let p = path.to_path_buf();
        let report = tokio::task::spawn_blocking(move || analyzer.analyze(&p, context, &patterns)).await.ok()?;
        let stored = StoredCrash {
            dump_path: key,
            server_key: report.context.server_key.clone(),
            profile_id: report.context.profile_id.clone(),
            mods: report.context.mods.clone(),
            report: report.clone(),
        };
        if let Err(e) = self.db.lock().unwrap().upsert(&stored) {
            tracing::error!(error = %e, "crash: storing report failed");
            return None;
        }
        if live && previous.is_none() {
            {
                let db = self.db.lock().unwrap();
                self.tracker.lock().unwrap().mark_crashed(report.at as i64, Some(&db));
            }
            self.events.publish(CoreEvent::CrashDetected {
                crash_id: report.id.clone(),
                signature: report.signature.clone(),
                module: report.dump.as_ref().and_then(|d| d.module.clone()),
                summary: report.summary.clone(),
                confidence: to_core(report.confidence),
                at: report.at as i64,
            });
        }
        (self.ui)(&report.id);
        tracing::info!(id = %report.id, sig = %report.short_signature, confidence = report.confidence.as_str(), live, "crash analysed");
        Some(report)
    }

    /// Re-analyse a stored crash (new KB, logs that appeared later, …).
    pub async fn reanalyze(&self, id: &str) -> Result<CrashReport, String> {
        let stored = self.get(id)?.ok_or_else(|| "crash.not_found".to_string())?;
        if !Path::new(&stored.dump_path).is_file() {
            return Err("crash.dump_missing".into());
        }
        self.ingest(Path::new(&stored.dump_path), false, true).await.ok_or_else(|| "crash.analysis_failed".into())
    }

    /// Dumps from the last `SCAN_DAYS` that are not in the database yet (or were analysed by an
    /// older analyser), oldest first.
    pub fn pending_scan(&self, crashes_dir: &Path, now_ms: i64) -> Vec<PathBuf> {
        let cutoff = now_ms - SCAN_DAYS * 86_400_000;
        let Ok(rd) = std::fs::read_dir(crashes_dir) else { return Vec::new() };
        let mut files: Vec<(i64, PathBuf)> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| analyzer::is_crash_dump(p))
            .filter_map(|p| {
                let t = std::fs::metadata(&p).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as i64;
                (t >= cutoff).then_some((t, p))
            })
            .collect();
        files.sort();
        let db = self.db.lock().unwrap();
        files.into_iter().map(|(_, p)| p).filter(|p| !db.has_dump(&p.to_string_lossy(), ANALYZER_VERSION).unwrap_or(false)).collect()
    }

    pub async fn initial_scan(&self) -> usize {
        let Some(a) = self.analyzer() else { return 0 };
        let pending = self.pending_scan(&a.sources.crashes_dir, l911_core::now_ms());
        let mut n = 0;
        for p in pending {
            if self.ingest(&p, false, false).await.is_some() {
                n += 1;
            }
        }
        self.flags.lock().unwrap().initial_scan_done = true;
        n
    }

    /// Wait until `path` stopped growing for `stable_for`, then (briefly) for its `.gamelog`.
    pub async fn wait_stable(&self, path: &Path) -> bool {
        if !wait_size_stable(path, self.timing.stable_for).await {
            return false;
        }
        let gamelog = PathBuf::from(format!("{}.gamelog", path.display()));
        let deadline = tokio::time::Instant::now() + self.timing.gamelog_wait;
        while tokio::time::Instant::now() < deadline && !gamelog.exists() {
            tokio::time::sleep(POLL).await;
        }
        if gamelog.exists() {
            let _ = wait_size_stable(&gamelog, self.timing.stable_for.min(Duration::from_secs(1))).await;
        }
        true
    }

    /// Watch `crashes\` until the process ends. Creates nothing: if the folder is missing it
    /// waits for it to appear.
    pub async fn watch(self: Arc<Self>) {
        let dir = loop {
            match self.analyzer() {
                Some(a) if a.sources.crashes_dir.is_dir() => break a.sources.crashes_dir.clone(),
                _ => tokio::time::sleep(Duration::from_secs(30)).await,
            }
        };
        self.flags.lock().unwrap().crashes_dir_found = true;
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<PathBuf>();
        let mut watcher = match notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            if let Ok(ev) = res {
                if matches!(ev.kind, EventKind::Create(_) | EventKind::Modify(_)) {
                    for p in ev.paths {
                        if analyzer::is_crash_dump(&p) {
                            let _ = tx.send(p);
                        }
                    }
                }
            }
        }) {
            Ok(w) => w,
            Err(e) => {
                tracing::error!(error = %e, "crash: cannot create watcher");
                return;
            }
        };
        if let Err(e) = watcher.watch(&dir, RecursiveMode::NonRecursive) {
            tracing::error!(error = %e, "crash: cannot watch crashes dir");
            return;
        }
        self.flags.lock().unwrap().watching = true;
        let pending: Arc<Mutex<std::collections::HashSet<PathBuf>>> = Arc::default();
        while let Some(path) = rx.recv().await {
            if !pending.lock().unwrap().insert(path.clone()) {
                continue; // already waiting for this file
            }
            let me = self.clone();
            let pending = pending.clone();
            tokio::spawn(async move {
                if me.wait_stable(&path).await {
                    me.ingest(&path, true, false).await;
                }
                pending.lock().unwrap().remove(&path);
            });
        }
        drop(watcher);
    }
}

async fn wait_size_stable(path: &Path, stable_for: Duration) -> bool {
    let start = tokio::time::Instant::now();
    let mut last: Option<u64> = None;
    let mut since = tokio::time::Instant::now();
    loop {
        let size = std::fs::metadata(path).map(|m| m.len()).ok();
        match (size, last) {
            (None, _) => {
                if start.elapsed() > Duration::from_secs(5) {
                    return false; // deleted
                }
            }
            (Some(s), Some(l)) if s == l && s > 0 => {
                if since.elapsed() >= stable_for {
                    return true;
                }
            }
            (Some(s), _) => {
                last = Some(s);
                since = tokio::time::Instant::now();
            }
        }
        if start.elapsed() > GIVE_UP {
            return false;
        }
        tokio::time::sleep(POLL).await;
    }
}
