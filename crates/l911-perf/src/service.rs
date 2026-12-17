//! The performance section's state and behaviour, independent of Tauri (tests drive it directly).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use l911_core::events::CoreEvent;
use l911_core::journal::{JournalEntry, UndoHandler, SCOPE_MANUAL};
use l911_core::{now_ms, Core, ErrorPayload};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use specta::Type;

use crate::autotune::{AutoTune, Measurement, Phase};
use crate::benchmark::{self, Comparison};
use crate::db::{BenchmarkRow, PerfDb};
use crate::error::{PerfError, PerfResult};
use crate::gta_settings::{self, GtaSettings};
use crate::live::{self, CaptureState, Live, LiveSample};
use crate::sensors::{GpuInfo, Sensors};
use crate::settings::PerfSettings;
use crate::system::{AdminApi, SystemApi};
use crate::tweaks::{self, SessionState, TweakEnv, TweakInfo, TweakKind};
use crate::vram::{self, Preset, VramEstimate, VramTable};

/// Journal kind of session tweaks (payload `{ tweak_id, before }`).
pub const JOURNAL_KIND: &str = "perf.session_tweak";
/// UI events of this section.
pub const EV_SAMPLE: &str = "perf://sample";
pub const EV_BENCHMARK: &str = "perf://benchmark";
pub const EV_TWEAKS: &str = "perf://tweaks";
pub const EV_AUTOTUNE: &str = "perf://autotune";
/// Helper keep-alive while PresentMon runs (the helper exits after 10 idle minutes).
const KEEPALIVE: Duration = Duration::from_secs(120);

pub type Emitter = Arc<dyn Fn(&str, Value) + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct LiveState {
    pub running: bool,
    pub game_running: bool,
    pub capture: CaptureState,
    pub history: Vec<LiveSample>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum BenchmarkEvent {
    Running { label: String, elapsed_s: u32, total_s: u32, fps: Option<f32> },
    Done { id: i64 },
    Failed { message: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct BenchmarkReport {
    pub benchmark: BenchmarkRow,
    /// Latest earlier benchmark that is a fair baseline (same scene, server, window).
    pub baseline: Option<BenchmarkRow>,
    pub comparison: Option<Comparison>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct AutoTuneView {
    pub tune: AutoTune,
    /// What the user has to do now.
    pub instruction: AutoTuneInstruction,
    pub scene: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum AutoTuneInstruction {
    /// Close the game so the next configuration can be written.
    CloseGame,
    /// Start the game, stand at the scene, press the benchmark hotkey.
    Measure,
    Done,
    Cancelled,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct RevertAllReport {
    pub reverted: Vec<String>,
    pub failed: Vec<(String, String)>,
}

struct AutoTuneRun {
    tune: AutoTune,
    /// Raw values of every knob before auto-tune started (cancel restores them).
    original: BTreeMap<String, String>,
    /// Configuration that still has to be written (the game was running).
    pending_write: bool,
}

#[derive(Default)]
struct Context {
    server_key: Option<String>,
    profile_id: Option<String>,
    vram_baseline: Option<u32>,
    vram_peak: Option<u32>,
    game_started_at: Option<i64>,
}

pub struct PerfService {
    pub core: Arc<Core>,
    pub db: Arc<PerfDb>,
    pub sys: Arc<dyn SystemApi>,
    pub admin: Arc<dyn AdminApi>,
    pub session: Arc<SessionState>,
    pub live: Live,
    sensors: Arc<Mutex<Box<dyn Sensors>>>,
    gpu: Mutex<Option<GpuInfo>>,
    vram_table: VramTable,
    emit: Emitter,
    ctx: Mutex<Context>,
    autotune: Mutex<Option<AutoTuneRun>>,
    bench_task: Mutex<Option<tokio::task::JoinHandle<()>>>,
    /// Test hook: overrides `gta5_settings.xml` / `visualsettings.dat` locations.
    pub paths_override: Mutex<Option<(Option<PathBuf>, Option<PathBuf>)>>,
}

impl PerfService {
    pub fn new(
        core: Arc<Core>,
        db: PerfDb,
        sys: Arc<dyn SystemApi>,
        admin: Arc<dyn AdminApi>,
        sensors: Box<dyn Sensors>,
        vram_table: VramTable,
        emit: Emitter,
    ) -> Arc<Self> {
        Arc::new(PerfService {
            core,
            db: Arc::new(db),
            sys,
            admin,
            session: Arc::new(SessionState::default()),
            live: Live::default(),
            sensors: Arc::new(Mutex::new(sensors)),
            gpu: Mutex::new(None),
            vram_table,
            emit,
            ctx: Mutex::new(Context::default()),
            autotune: Mutex::new(None),
            bench_task: Mutex::new(None),
            paths_override: Mutex::new(None),
        })
    }

    pub fn settings(&self) -> PerfSettings {
        self.core.settings.load::<PerfSettings>().unwrap_or_default()
    }

    pub fn gpu_info(&self) -> GpuInfo {
        let mut g = self.gpu.lock().expect("gpu");
        if g.is_none() {
            *g = Some(self.sensors.lock().expect("sensors").info());
        }
        g.clone().unwrap_or_default()
    }

    fn file_paths(&self) -> (Option<PathBuf>, Option<PathBuf>) {
        if let Some(p) = self.paths_override.lock().expect("paths").clone() {
            return p;
        }
        match self.core.paths() {
            Ok(p) => (
                Some(p.citizenfx_dir.join("gta5_settings.xml")),
                Some(p.citizen_dir().join("common").join("data").join("visualsettings.dat")),
            ),
            Err(_) => (None, None),
        }
    }

    pub fn vram_factor(&self) -> f64 {
        vram::learn_factor(&self.db.vram_samples(20).unwrap_or_default())
    }

    pub fn env(&self) -> TweakEnv {
        let (gta, visual) = self.file_paths();
        TweakEnv {
            core: self.core.clone(),
            sys: self.sys.clone(),
            admin: self.admin.clone(),
            session: self.session.clone(),
            settings: self.settings(),
            gta_settings: gta,
            visualsettings: visual,
            vram_table: self.vram_table.clone(),
            vram_factor: self.vram_factor(),
            vram_total_mb: self.gpu_info().vram_total_mb,
        }
    }

    // ------------------------------------------------------------- tweaks

    pub fn tweaks(&self) -> PerfResult<Vec<TweakInfo>> {
        let env = self.env();
        let mut out = Vec::new();
        for m in tweaks::ALL {
            let open = self.db.open_apply(m.id)?;
            let st = tweaks::status(&env, m.id, open.as_ref().map(|o| &o.after))?;
            let (fps_before, fps_after) = open
                .as_ref()
                .map(|o| {
                    let b = o.benchmark_before.and_then(|id| self.db.benchmark(id).ok().flatten()).map(|b| b.avg_fps);
                    let a = o.benchmark_after.and_then(|id| self.db.benchmark(id).ok().flatten()).map(|b| b.avg_fps);
                    (b, a)
                })
                .unwrap_or((None, None));
            out.push(TweakInfo {
                id: m.id.into(),
                level: m.level,
                kind: m.kind,
                needs_admin: m.needs_admin,
                revert: m.revert,
                available: st.available,
                detail: st.detail,
                applied: st.applied,
                enabled: m.kind == TweakKind::Session && env.settings.session_tweaks.iter().any(|t| t == m.id),
                fps_before,
                fps_after,
            });
        }
        Ok(out)
    }

    fn latest_benchmark_id(&self) -> Option<i64> {
        self.db.benchmarks(1).ok().and_then(|v| v.first().map(|b| b.id))
    }

    fn publish_tweak(&self, id: &str, applied: bool) {
        self.core.events.publish(CoreEvent::TweakChanged { tweak_id: id.into(), applied, fps_before: None, fps_after: None });
        (self.emit)(EV_TWEAKS, json!({ "tweak_id": id, "applied": applied }));
    }

    /// Persistent tweak: apply now. Session tweak: enable for PLAY, and apply now if the game runs.
    pub async fn tweak_apply(&self, id: &str) -> PerfResult<Vec<TweakInfo>> {
        let m = tweaks::meta(id)?;
        if m.kind == TweakKind::Session {
            let env = self.env();
            let st = tweaks::status(&env, id, None)?;
            if !st.available {
                return Err(PerfError::Unavailable(st.detail.unwrap_or_default()));
            }
            self.core.settings.update::<PerfSettings>(|s| {
                if !s.session_tweaks.iter().any(|t| t == id) {
                    s.session_tweaks.push(id.to_string());
                }
            })?;
            if self.core.game.status().game_pid.is_some() {
                self.apply_session_now(id, SCOPE_MANUAL, None).await?;
            }
            self.publish_tweak(id, true);
            return self.tweaks();
        }
        // Presets exclude each other: undo the one in effect first.
        if id.starts_with("game.preset_") {
            for other in tweaks::ALL.iter().filter(|o| o.id.starts_with("game.preset_") && o.id != id) {
                if self.db.open_apply(other.id)?.is_some() {
                    self.revert_logged(other.id).await?;
                }
            }
        }
        if let Some(open) = self.db.open_apply(id)? {
            // Re-apply on top of our own change: undo it first so "before" stays the original.
            let _ = open;
            self.revert_logged(id).await?;
        }
        let env = self.env();
        let ch = tweaks::apply(&env, id).await?;
        self.db.log_tweak(now_ms(), id, true, &ch.before, &ch.after, self.latest_benchmark_id())?;
        self.publish_tweak(id, true);
        self.tweaks()
    }

    async fn revert_logged(&self, id: &str) -> PerfResult<()> {
        let Some(open) = self.db.open_apply(id)? else { return Ok(()) };
        tweaks::revert(&self.env(), id, &open.before).await?;
        self.db.mark_kept(open.id, false)?;
        self.db.log_tweak(now_ms(), id, false, &open.after, &open.before, None)?;
        Ok(())
    }

    pub async fn tweak_revert(&self, id: &str) -> PerfResult<Vec<TweakInfo>> {
        let m = tweaks::meta(id)?;
        if m.kind == TweakKind::Session {
            self.core.settings.update::<PerfSettings>(|s| s.session_tweaks.retain(|t| t != id))?;
            self.revert_session_now(id).await;
        } else {
            if self.db.open_apply(id)?.is_none() && m.id == "win.game_mode" {
                // Applied before we ever touched it: nothing of ours to undo.
                return Err(PerfError::Unavailable("not changed by 911 Launcher".into()));
            }
            self.revert_logged(id).await?;
        }
        self.publish_tweak(id, false);
        self.tweaks()
    }

    /// Applies a session tweak with a journal entry written first.
    pub async fn apply_session_now(&self, id: &str, scope: &str, step: Option<&str>) -> PerfResult<()> {
        let env = self.env();
        let before = tweaks::plan_session(&env, id)?;
        let jid = self.core.journal.record(scope, step, JOURNAL_KIND, &format!("perf: {id}"), json!({ "tweak_id": id, "before": before }))?;
        match tweaks::apply_session(&env, id, before).await {
            Ok(ch) => {
                self.db.log_tweak(now_ms(), id, true, &ch.before, &ch.after, self.latest_benchmark_id())?;
                Ok(())
            }
            Err(e) => {
                let _ = self.core.journal.complete(&jid);
                Err(e)
            }
        }
    }

    /// Undoes a session tweak now (its journal entries, whatever their scope).
    pub async fn revert_session_now(&self, id: &str) {
        let id = id.to_string();
        let report = self.core.journal.revert_where(|e| e.kind == JOURNAL_KIND && e.payload["tweak_id"] == id.as_str()).await;
        if !report.failed.is_empty() {
            tracing::warn!(?report, "session tweak revert failed");
        }
    }

    /// Undo handler body (journal → here).
    pub async fn undo_session(&self, tweak_id: &str, before: &Value) -> PerfResult<()> {
        tweaks::revert(&self.env(), tweak_id, before).await?;
        if let Some(open) = self.db.open_apply(tweak_id)? {
            self.db.mark_kept(open.id, false)?;
            self.db.log_tweak(now_ms(), tweak_id, false, &open.after, &open.before, None)?;
        }
        (self.emit)(EV_TWEAKS, json!({ "tweak_id": tweak_id, "applied": false }));
        Ok(())
    }

    /// Everything back: every open apply reverted, session tweaks disabled and undone.
    pub async fn revert_all(&self) -> PerfResult<RevertAllReport> {
        let mut rep = RevertAllReport::default();
        self.core.settings.update::<PerfSettings>(|s| s.session_tweaks.clear())?;
        let r = self.core.journal.revert_where(|e| e.kind == JOURNAL_KIND).await;
        for f in r.failed {
            rep.failed.push((f.kind, f.error));
        }
        for m in tweaks::ALL {
            if self.db.open_apply(m.id)?.is_none() {
                continue;
            }
            let res = if m.kind == TweakKind::Session {
                // Journal entry already undone above; close the log row.
                let open = self.db.open_apply(m.id)?.expect("open");
                self.db.mark_kept(open.id, false)?;
                self.db.log_tweak(now_ms(), m.id, false, &open.after, &open.before, None).map(|_| ())
            } else {
                self.revert_logged(m.id).await
            };
            match res {
                Ok(()) => rep.reverted.push(m.id.into()),
                Err(e) => rep.failed.push((m.id.into(), e.to_string())),
            }
        }
        if let Some(h) = self.session.standby_task.lock().expect("session").take() {
            h.abort();
        }
        (self.emit)(EV_TWEAKS, json!({ "revert_all": true }));
        Ok(rep)
    }

    // ------------------------------------------------------------- VRAM

    pub fn vram_estimate(&self) -> PerfResult<VramEstimate> {
        let (gta, _) = self.file_paths();
        let p = gta.filter(|p| p.is_file()).ok_or_else(|| PerfError::Unavailable("gta5_settings.xml not found".into()))?;
        let text = std::fs::read_to_string(&p).map_err(|e| PerfError::SettingsFile(e.to_string()))?;
        Ok(vram::estimate(&self.vram_table, &GtaSettings::parse(&text), self.vram_factor(), self.gpu_info().vram_total_mb))
    }

    // ------------------------------------------------------------- live

    pub fn live_state(&self) -> LiveState {
        LiveState {
            running: self.live.is_running(),
            game_running: self.core.game.status().game_pid.is_some(),
            capture: self.live.capture.lock().expect("capture").clone(),
            history: self.live.history(),
        }
    }

    /// Starts the 1-second ticker (sensors always; frames when PresentMon captures).
    pub fn live_start(self: &Arc<Self>) {
        let mut t = self.live.ticker.lock().expect("ticker");
        if t.as_ref().is_some_and(|h| !h.is_finished()) {
            return;
        }
        let me = self.clone();
        *t = Some(tokio::spawn(async move {
            let mut iv = tokio::time::interval(Duration::from_secs(1));
            iv.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut since_keepalive = Duration::ZERO;
            loop {
                iv.tick().await;
                me.tick_once();
                since_keepalive += Duration::from_secs(1);
                if since_keepalive >= KEEPALIVE {
                    since_keepalive = Duration::ZERO;
                    if me.live.capture.lock().expect("capture").capturing {
                        let _ = me.core.helper.ping().await;
                    }
                }
            }
        }));
        drop(t);
        if self.core.game.status().game_pid.is_some() {
            let me = self.clone();
            tokio::spawn(async move { me.start_capture().await });
        }
    }

    /// One second of the live loop (public for tests).
    pub fn tick_once(&self) -> LiveSample {
        let reading = {
            let s = self.sensors.clone();
            let mut g = s.lock().expect("sensors");
            g.read()
        };
        let capturing = self.live.capture.lock().expect("capture").capturing;
        let sample = self.live.sink.lock().expect("sink").tick(now_ms(), reading, capturing);
        let game_running = self.core.game.status().game_pid.is_some();
        if game_running {
            let mut c = self.ctx.lock().expect("ctx");
            if let (Some(base), Some(used)) = (c.vram_baseline, reading.vram_used_mb) {
                let obs = used.saturating_sub(base);
                c.vram_peak = Some(c.vram_peak.unwrap_or(0).max(obs));
            }
        }
        if let Some(fps) = sample.fps {
            self.core.events.publish(CoreEvent::PerfSample {
                fps,
                low1: sample.low1.unwrap_or(fps),
                frametime_ms: sample.frametime_ms.unwrap_or(0.0),
                gpu_temp: reading.gpu_temp,
                cpu_temp: reading.cpu_temp,
                vram_mb: reading.vram_used_mb,
                vram_total_mb: reading.vram_total_mb,
                ram_mb: reading.ram_used_mb,
                ping_ms: self.core.ping.get(sample.at),
                at: sample.at,
            });
        }
        self.live.push_history(sample.clone());
        (self.emit)(EV_SAMPLE, serde_json::to_value(&sample).unwrap_or_default());
        sample
    }

    pub async fn live_stop(&self) {
        if let Some(h) = self.live.ticker.lock().expect("ticker").take() {
            h.abort();
        }
        self.stop_capture().await;
    }

    fn game_process_name(&self) -> Option<String> {
        let st = self.core.game.status();
        let pid = st.game_pid?;
        self.sys.process_name(pid).or_else(|| {
            Some(match (st.cl2, st.build) {
                (true, Some(b)) => format!("FiveM_cl2_b{b}_GTAProcess.exe"),
                (false, Some(b)) => format!("FiveM_b{b}_GTAProcess.exe"),
                (true, None) => "FiveM_cl2_GTAProcess.exe".into(),
                (false, None) => "FiveM_GTAProcess.exe".into(),
            })
        })
    }

    /// Starts PresentMon on the running game through the helper.
    pub async fn start_capture(&self) {
        let Some(name) = self.game_process_name() else { return };
        if self.live.capture.lock().expect("capture").capturing {
            return;
        }
        self.live.sink.lock().expect("sink").agg.reset();
        let reader = match live::spawn_pipe_reader(self.live.sink.clone(), name.clone()) {
            Ok(h) => h,
            Err(e) => {
                self.set_capture(false, Some(name), Some(format!("pipe: {e}")));
                return;
            }
        };
        if let Some(old) = self.live.reader.lock().expect("reader").replace(reader) {
            old.abort();
        }
        match self.core.helper.start_presentmon(&name).await {
            Ok(()) => self.set_capture(true, Some(name), None),
            Err(e) => {
                if let Some(h) = self.live.reader.lock().expect("reader").take() {
                    h.abort();
                }
                let p: ErrorPayload = e.into();
                self.set_capture(false, Some(name), Some(p.detail.unwrap_or(p.code)));
            }
        }
    }

    fn set_capture(&self, capturing: bool, process_name: Option<String>, error: Option<String>) {
        *self.live.capture.lock().expect("capture") = CaptureState { capturing, process_name, error };
    }

    pub async fn stop_capture(&self) {
        let was = self.live.capture.lock().expect("capture").capturing;
        if was {
            let _ = self.core.helper.stop_presentmon().await;
        }
        if let Some(h) = self.live.reader.lock().expect("reader").take() {
            h.abort();
        }
        let mut c = self.live.capture.lock().expect("capture");
        c.capturing = false;
    }

    // ------------------------------------------------------------- game / context events

    pub async fn on_event(self: &Arc<Self>, e: &CoreEvent) {
        match e {
            CoreEvent::ServerConnected { server_key, endpoint, .. } => {
                self.ctx.lock().expect("ctx").server_key = server_key.clone().or_else(|| Some(endpoint.clone()));
            }
            CoreEvent::ProfileActivated { profile_id } => {
                self.ctx.lock().expect("ctx").profile_id = Some(profile_id.clone());
            }
            CoreEvent::GameStarted { .. } => {
                {
                    let mut c = self.ctx.lock().expect("ctx");
                    c.vram_baseline = self.live.last().and_then(|s| s.sensors.vram_used_mb);
                    c.vram_peak = None;
                    c.game_started_at = Some(now_ms());
                }
                let s = self.settings();
                if s.session_tweaks.iter().any(|t| t == "proc.priority") {
                    if let Err(e) = self.apply_session_now("proc.priority", SCOPE_MANUAL, None).await {
                        tracing::warn!(%e, "priority tweak");
                    }
                }
                if s.auto_live {
                    self.live_start();
                    // live_start starts the capture only if the game was already seen; make sure.
                    self.start_capture().await;
                }
            }
            CoreEvent::GameExited { duration_s, .. } => {
                self.stop_capture().await;
                if let Some(h) = self.bench_task.lock().expect("bench").take() {
                    h.abort();
                    self.live.sink.lock().expect("sink").bench = None;
                    (self.emit)(EV_BENCHMARK, serde_json::to_value(BenchmarkEvent::Failed { message: "game exited".into() }).unwrap_or_default());
                }
                // Session tweaks applied outside PLAY (manual toggles, priority at start).
                let _ = self.core.journal.revert_where(|e| e.kind == JOURNAL_KIND && e.scope == SCOPE_MANUAL).await;
                self.learn_vram(*duration_s);
                self.write_pending_autotune().await;
            }
            _ => {}
        }
    }

    fn learn_vram(&self, duration_s: u64) {
        let peak = self.ctx.lock().expect("ctx").vram_peak.take();
        if duration_s < 120 {
            return;
        }
        if let (Some(peak), Ok(est)) = (peak, self.vram_estimate()) {
            if peak >= 256 {
                let _ = self.db.add_vram_sample(now_ms(), est.raw_mb, peak);
            }
        }
    }

    // ------------------------------------------------------------- benchmark

    pub fn benchmark_start(self: &Arc<Self>, label: &str) -> PerfResult<()> {
        let mut bt = self.bench_task.lock().expect("bench");
        if bt.as_ref().is_some_and(|h| !h.is_finished()) {
            return Err(PerfError::BenchmarkRunning);
        }
        if self.core.game.status().game_pid.is_none() {
            return Err(PerfError::GameNotRunning);
        }
        if !self.live.history().iter().rev().take(3).any(|s| s.frames > 0) {
            return Err(PerfError::NoFrames);
        }
        self.live.sink.lock().expect("sink").bench = Some(Vec::new());
        let me = self.clone();
        let label = label.to_string();
        *bt = Some(tokio::spawn(async move {
            let started = now_ms();
            for s in 1..=benchmark::DURATION_S {
                tokio::time::sleep(Duration::from_secs(1)).await;
                let fps = me.live.last().and_then(|l| l.fps);
                (me.emit)(EV_BENCHMARK, serde_json::to_value(BenchmarkEvent::Running { label: label.clone(), elapsed_s: s, total_s: benchmark::DURATION_S, fps }).unwrap_or_default());
            }
            let frames = me.live.sink.lock().expect("sink").bench.take().unwrap_or_default();
            let ev = match me.finish_benchmark(&label, started, &frames) {
                Ok(id) => BenchmarkEvent::Done { id },
                Err(e) => BenchmarkEvent::Failed { message: e.to_string() },
            };
            (me.emit)(EV_BENCHMARK, serde_json::to_value(ev).unwrap_or_default());
        }));
        Ok(())
    }

    /// Stores a finished run; links "after" of recent tweak applies; feeds auto-tune.
    pub fn finish_benchmark(&self, label: &str, started: i64, frames: &[crate::presentmon::Frame]) -> PerfResult<i64> {
        let settings = self.settings();
        let hist: Vec<LiveSample> = self.live.history().into_iter().filter(|s| s.at >= started).collect();
        let gpu_temp_max = hist.iter().filter_map(|s| s.sensors.gpu_temp).reduce(f32::max);
        let vram_max = hist.iter().filter_map(|s| s.sensors.vram_used_mb).max();
        let samples = benchmark::summarize(frames, &settings.benchmark_scene, gpu_temp_max, vram_max);
        if samples.stats.frames < benchmark::MIN_FRAMES / 4 {
            return Err(PerfError::NoFrames);
        }
        let (server, profile) = {
            let c = self.ctx.lock().expect("ctx");
            (c.server_key.clone(), c.profile_id.clone())
        };
        let at = now_ms();
        let id = self.db.insert_benchmark(at, label, server.as_deref(), profile.as_deref(), &samples)?;
        for row in self.db.attach_benchmark_after(id, at)? {
            let before = row.benchmark_before.and_then(|b| self.db.benchmark(b).ok().flatten()).map(|b| b.avg_fps);
            self.core.events.publish(CoreEvent::TweakChanged { tweak_id: row.tweak_id, applied: row.applied, fps_before: before, fps_after: Some(samples.stats.avg_fps) });
        }
        // Auto-tune waits for exactly this.
        let mut at_guard = self.autotune.lock().expect("autotune");
        if let Some(run) = at_guard.as_mut() {
            if run.tune.phase == Phase::Measure {
                let _ = run.tune.record(Measurement { benchmark_id: id, avg_fps: samples.stats.avg_fps, low1: samples.stats.low1 });
                run.pending_write = true;
            }
        }
        drop(at_guard);
        Ok(id)
    }

    pub fn benchmark_result(&self, id: i64) -> PerfResult<BenchmarkReport> {
        let b = self.db.benchmark(id)?.ok_or(PerfError::BenchmarkNotFound(id))?;
        let hist = self.db.benchmarks(200)?;
        let win = self.settings().fair_window_minutes;
        let baseline = benchmark::fair_baseline(&b, &hist, win).cloned();
        let comparison = baseline.as_ref().map(|base| benchmark::compare(base, &b, win));
        Ok(BenchmarkReport { benchmark: b, baseline, comparison })
    }

    // ------------------------------------------------------------- auto-tune

    pub async fn autotune_start(&self) -> PerfResult<AutoTuneView> {
        let env = self.env();
        let p = env.gta_settings.clone().filter(|p| p.is_file()).ok_or_else(|| PerfError::Unavailable("gta5_settings.xml not found".into()))?;
        let text = std::fs::read_to_string(&p).map_err(|e| PerfError::SettingsFile(e.to_string()))?;
        let s = GtaSettings::parse(&text);
        let vram = self.gpu_info().vram_total_mb.unwrap_or(4096);
        let start = Preset::for_vram(vram).for_card(&self.vram_table, &s, env.vram_factor, Some(vram));
        let original: BTreeMap<String, String> = crate::autotune::KNOBS.iter().filter_map(|(k, _, _)| s.values.get(*k).map(|v| (k.to_string(), v.clone()))).collect();
        let tune = AutoTune::new(start, env.settings.autotune_target_low1 as f32);
        *self.autotune.lock().expect("autotune") = Some(AutoTuneRun { tune, original, pending_write: true });
        self.write_pending_autotune().await;
        self.autotune_view().ok_or_else(|| PerfError::AutoTune("not started".into()))
    }

    /// Writes the configuration of the current step if the game is closed.
    async fn write_pending_autotune(&self) {
        let (config, done_best) = {
            let g = self.autotune.lock().expect("autotune");
            let Some(run) = g.as_ref() else { return };
            if !run.pending_write || self.core.is_running() {
                return;
            }
            match run.tune.phase {
                Phase::Measure => (Some(run.tune.current().config.clone()), false),
                Phase::Done => (run.tune.best_config().cloned(), true),
                Phase::Cancelled => (None, false),
            }
        };
        let Some(config) = config else { return };
        match self.write_gta_config(&config, "perf: auto-tune").await {
            Ok(()) => {
                if let Some(run) = self.autotune.lock().expect("autotune").as_mut() {
                    run.pending_write = false;
                }
                if done_best {
                    let _ = self.core.settings.update::<AutoProfile>(|p| p.values = config.clone());
                }
            }
            Err(e) => tracing::warn!(%e, "auto-tune write"),
        }
        if let Some(v) = self.autotune_view() {
            (self.emit)(EV_AUTOTUNE, serde_json::to_value(v).unwrap_or_default());
        }
    }

    async fn write_gta_config(&self, config: &BTreeMap<String, f64>, reason: &str) -> PerfResult<()> {
        self.core.ensure_can_write()?;
        let (gta, _) = self.file_paths();
        let p = gta.filter(|p| p.is_file()).ok_or_else(|| PerfError::Unavailable("gta5_settings.xml not found".into()))?;
        let text = std::fs::read_to_string(&p).map_err(|e| PerfError::SettingsFile(e.to_string()))?;
        let present: BTreeMap<String, f64> = {
            let s = GtaSettings::parse(&text);
            config.iter().filter(|(k, _)| s.values.contains_key(*k)).map(|(k, v)| (k.clone(), *v)).collect()
        };
        let new_text = gta_settings::apply_changes(&text, &present)?;
        if new_text != text {
            self.core.backups.capture_async(vec![p.clone()], reason.into(), "perf".into()).await?;
            l911_core::fsutil::write_atomic(&p, new_text.as_bytes())?;
        }
        Ok(())
    }

    /// Swaps the sensor source (tests; also lets a future GPU hot-swap re-init NVML).
    pub fn replace_sensors(&self, sensors: Box<dyn Sensors>) {
        *self.sensors.lock().expect("sensors") = sensors;
    }

    pub fn autotune_view(&self) -> Option<AutoTuneView> {
        let g = self.autotune.lock().expect("autotune");
        let run = g.as_ref()?;
        let instruction = match run.tune.phase {
            Phase::Done => AutoTuneInstruction::Done,
            Phase::Cancelled => AutoTuneInstruction::Cancelled,
            Phase::Measure if run.pending_write => AutoTuneInstruction::CloseGame,
            Phase::Measure => AutoTuneInstruction::Measure,
        };
        Some(AutoTuneView { tune: run.tune.clone(), instruction, scene: self.settings().benchmark_scene })
    }

    /// Feeds a benchmark by hand (normally automatic when a benchmark finishes during auto-tune).
    pub async fn autotune_next(&self, benchmark_id: Option<i64>) -> PerfResult<AutoTuneView> {
        {
            let mut g = self.autotune.lock().expect("autotune");
            let run = g.as_mut().ok_or_else(|| PerfError::AutoTune("not started".into()))?;
            if let Some(id) = benchmark_id {
                let b = self.db.benchmark(id)?.ok_or(PerfError::BenchmarkNotFound(id))?;
                run.tune.record(Measurement { benchmark_id: id, avg_fps: b.avg_fps, low1: b.low1 }).map_err(PerfError::AutoTune)?;
                run.pending_write = true;
            }
        }
        self.write_pending_autotune().await;
        self.autotune_view().ok_or_else(|| PerfError::AutoTune("not started".into()))
    }

    pub async fn autotune_cancel(&self) -> PerfResult<()> {
        let run = self.autotune.lock().expect("autotune").take();
        let Some(mut run) = run else { return Ok(()) };
        run.tune.cancel();
        // Put the original values back (needs the game closed; otherwise left for the user).
        let (gta, _) = self.file_paths();
        if let Some(p) = gta.filter(|p| p.is_file()) {
            self.core.ensure_can_write()?;
            let text = std::fs::read_to_string(&p).map_err(|e| PerfError::SettingsFile(e.to_string()))?;
            let mut out = text.clone();
            for (k, raw) in &run.original {
                let open = format!("<{k} ");
                if let Some(start) = out.find(&open) {
                    if let Some(rel) = out[start..].find("value=\"") {
                        let vpos = start + rel + 7;
                        if let Some(len) = out[vpos..].find('"') {
                            out.replace_range(vpos..vpos + len, raw);
                        }
                    }
                }
            }
            if out != text {
                self.core.backups.capture_async(vec![p.clone()], "perf: auto-tune cancel".into(), "perf".into()).await?;
                l911_core::fsutil::write_atomic(&p, out.as_bytes())?;
            }
        }
        (self.emit)(EV_AUTOTUNE, json!(null));
        Ok(())
    }
}

/// The "Auto" profile auto-tune saves (`settings/perf_auto.json`); the profiles section imports it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct AutoProfile {
    pub values: BTreeMap<String, f64>,
}

impl l911_core::SectionSettings for AutoProfile {
    const SECTION: &'static str = "perf_auto";
    const VERSION: u32 = 1;
}

/// Journal undo for session tweaks.
pub struct SessionUndo(pub std::sync::Weak<PerfService>);

#[l911_core::async_trait]
impl UndoHandler for SessionUndo {
    async fn undo(&self, e: &JournalEntry) -> Result<(), ErrorPayload> {
        let Some(svc) = self.0.upgrade() else { return Ok(()) };
        let id = e.payload["tweak_id"].as_str().unwrap_or_default().to_string();
        svc.undo_session(&id, &e.payload["before"]).await.map_err(ErrorPayload::from)
    }
}
