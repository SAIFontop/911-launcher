//! Section: performance (SYSTEM.md 2.6). UI: `ui/src/features/performance`.
//! Commands are called from the UI as `plugin:l911-perf|<command>`.
//!
//! Layout: [`presentmon`] + [`stats`] (frame maths), [`live`] (1 s loop), [`sensors`] (NVML/sysinfo),
//! [`benchmark`], [`tweaks`] (+ [`system`] OS access), [`vram`], [`autotune`], [`session`] (PLAY hook),
//! [`db`] (`perf.db`), [`service`] (state), [`overlay`] + [`hotkeys`] (in-game window).

pub mod autotune;
pub mod benchmark;
pub mod db;
pub mod error;
pub mod gta_settings;
pub mod hotkeys;
pub mod live;
pub mod overlay;
pub mod presentmon;
pub mod sensors;
pub mod service;
pub mod session;
pub mod settings;
pub mod stats;
pub mod system;
pub mod tweaks;
pub mod vram;

use std::sync::Arc;

use l911_core::{CoreExt, IpcResult};
use tauri::{
    plugin::{Builder, TauriPlugin},
    AppHandle, Emitter, Manager, Runtime, State,
};

use crate::db::{BenchmarkRow, PerfDb};
use crate::sensors::{GpuInfo, RealSensors};
use crate::service::{AutoProfile, AutoTuneView, BenchmarkReport, LiveState, PerfService, RevertAllReport, SessionUndo, JOURNAL_KIND};
use crate::settings::PerfSettings;
use crate::system::{CoreAdmin, RealSystem};
use crate::tweaks::TweakInfo;
use crate::vram::{VramEstimate, VramTable};

/// Managed state: the service.
pub struct PerfState(pub Arc<PerfService>);

#[tauri::command]

fn ping() -> &'static str {
    "perf ok"
}

/// Starts live monitoring: sensors every second, PresentMon on the game when it runs.
#[tauri::command]

async fn live_start(state: State<'_, PerfState>) -> IpcResult<LiveState> {
    state.0.live_start();
    Ok(state.0.live_state())
}

#[tauri::command]

async fn live_stop(state: State<'_, PerfState>) -> IpcResult<LiveState> {
    state.0.live_stop().await;
    Ok(state.0.live_state())
}

/// Current live state with the last two minutes of samples.
#[tauri::command]

fn live_state(state: State<'_, PerfState>) -> LiveState {
    state.0.live_state()
}

/// Starts a 60 s benchmark on the running game. Progress: `perf://benchmark`.
#[tauri::command]

async fn benchmark_start(state: State<'_, PerfState>, label: Option<String>) -> IpcResult<()> {
    let label = label.filter(|l| !l.trim().is_empty()).unwrap_or_else(|| "benchmark".into());
    Ok(state.0.benchmark_start(&label)?)
}

/// A benchmark with its fair baseline and comparison.
#[tauri::command]

fn benchmark_result(state: State<'_, PerfState>, id: i64) -> IpcResult<BenchmarkReport> {
    Ok(state.0.benchmark_result(id)?)
}

#[tauri::command]

fn benchmarks(state: State<'_, PerfState>, limit: Option<u32>) -> IpcResult<Vec<BenchmarkRow>> {
    Ok(state.0.db.benchmarks(limit.unwrap_or(20).min(500))?)
}

#[tauri::command]

fn tweaks(state: State<'_, PerfState>) -> IpcResult<Vec<TweakInfo>> {
    Ok(state.0.tweaks()?)
}

#[tauri::command]

async fn tweak_apply(state: State<'_, PerfState>, id: String) -> IpcResult<Vec<TweakInfo>> {
    Ok(state.0.tweak_apply(&id).await?)
}

#[tauri::command]

async fn tweak_revert(state: State<'_, PerfState>, id: String) -> IpcResult<Vec<TweakInfo>> {
    Ok(state.0.tweak_revert(&id).await?)
}

/// Reverts every tweak in effect and disables session tweaks.
#[tauri::command]

async fn revert_all(state: State<'_, PerfState>) -> IpcResult<RevertAllReport> {
    Ok(state.0.revert_all().await?)
}

#[tauri::command]

async fn autotune_start(state: State<'_, PerfState>) -> IpcResult<AutoTuneView> {
    Ok(state.0.autotune_start().await?)
}

/// Records `benchmark_id` for the current step (or just writes a pending configuration).
#[tauri::command]

async fn autotune_next(state: State<'_, PerfState>, benchmark_id: Option<i64>) -> IpcResult<AutoTuneView> {
    Ok(state.0.autotune_next(benchmark_id).await?)
}

#[tauri::command]

async fn autotune_cancel(state: State<'_, PerfState>) -> IpcResult<()> {
    Ok(state.0.autotune_cancel().await?)
}

#[tauri::command]

fn autotune_state(state: State<'_, PerfState>) -> Option<AutoTuneView> {
    state.0.autotune_view()
}

/// Shows or hides the in-game overlay. Returns `true` when it is now visible.
#[tauri::command]

fn overlay_toggle<R: Runtime>(app: AppHandle<R>) -> IpcResult<bool> {
    overlay::toggle(&app).map_err(|e| l911_core::ErrorPayload::new("perf.overlay", Some(e.to_string())))
}

#[tauri::command]

fn gpu_info(state: State<'_, PerfState>) -> GpuInfo {
    state.0.gpu_info()
}

#[tauri::command]

fn vram_estimate(state: State<'_, PerfState>) -> IpcResult<VramEstimate> {
    Ok(state.0.vram_estimate()?)
}

pub fn ipc<R: Runtime>() -> tauri_specta::Builder<R> {
    tauri_specta::Builder::<R>::new()
        .plugin_name("l911-perf")
        .commands(tauri_specta::collect_commands![
            ping,
            live_start,
            live_stop,
            live_state,
            benchmark_start,
            benchmark_result,
            benchmarks,
            tweaks,
            tweak_apply,
            tweak_revert,
            revert_all,
            autotune_start,
            autotune_next,
            autotune_cancel,
            autotune_state,
            overlay_toggle::<R>,
            gpu_info,
            vram_estimate,
        ])
        .typ::<PerfSettings>()
        .typ::<service::BenchmarkEvent>()
        .typ::<live::LiveSample>()
        .disable_serde_phases()
        .dangerously_cast_bigints_to_number()
}

fn load_vram_table<R: Runtime>(app: &AppHandle<R>) -> VramTable {
    let mut candidates = Vec::new();
    if let Ok(dir) = app.path().resource_dir() {
        candidates.push(dir.join("schemas").join("gta5_settings.json"));
    }
    if cfg!(debug_assertions) {
        candidates.push(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schemas/gta5_settings.json"));
    }
    for p in candidates {
        if let Ok(text) = std::fs::read_to_string(&p) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                tracing::info!(path = %p.display(), "VRAM table from schema");
                return VramTable::default().with_schema(&v);
            }
        }
    }
    VramTable::default()
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("l911-perf")
        .invoke_handler(ipc::<R>().invoke_handler())
        .setup(|app, _api| {
            let core = app.core();
            core.settings.register::<PerfSettings>();
            core.settings.register::<AutoProfile>();
            let db = PerfDb::open(&core.dirs.db_file("perf")).map_err(|e| e.to_string())?;
            let handle = app.clone();
            let emit: service::Emitter = Arc::new(move |name, payload| {
                let _ = handle.emit(name, payload);
            });
            let svc = PerfService::new(
                core.clone(),
                db,
                Arc::new(RealSystem),
                Arc::new(CoreAdmin(core.clone())),
                Box::new(RealSensors::new()),
                load_vram_table(app),
                emit,
            );
            core.journal.register_undo(JOURNAL_KIND, Arc::new(SessionUndo(Arc::downgrade(&svc))));
            core.preflight.register(Arc::new(session::PerfSessionStep(Arc::downgrade(&svc))));

            let mut rx = core.events.subscribe();
            let (svc2, app2) = (svc.clone(), app.clone());
            tauri::async_runtime::spawn(async move {
                loop {
                    match rx.recv().await {
                        Ok(e) => {
                            svc2.on_event(&e).await;
                            overlay::on_event(&app2, &svc2.settings(), &e);
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(_) => break,
                    }
                }
            });
            hotkeys::install(app.clone(), svc.clone());
            app.manage(PerfState(svc));
            Ok(())
        })
        .build()
}

#[cfg(test)]
mod ipc_bindings {
    #[test]
    fn ipc_bindings_up_to_date() {
        let target = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/features/performance/ipc.gen.ts");
        let tmp = tempfile::tempdir().unwrap();
        let fresh = tmp.path().join("ipc.gen.ts");
        super::ipc::<tauri::Wry>()
            .export(
                specta_typescript::Typescript::default().header("// @generated — L911_WRITE_BINDINGS=1 cargo test -p l911-perf ipc_bindings\n"),
                &fresh,
            )
            .unwrap();
        let fresh = std::fs::read_to_string(fresh).unwrap().replace("\r\n", "\n");
        if std::env::var_os("L911_WRITE_BINDINGS").is_some() {
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            std::fs::write(&target, &fresh).unwrap();
        } else {
            let old = std::fs::read_to_string(&target).unwrap_or_default().replace("\r\n", "\n");
            assert!(old == fresh, "stale bindings: L911_WRITE_BINDINGS=1 cargo test -p l911-perf ipc_bindings");
        }
    }
}
