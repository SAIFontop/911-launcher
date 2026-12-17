//! Section: repair (SYSTEM.md 2.4). UI: `ui/src/features/repair`.
//! Commands are called from the UI as `plugin:l911-repair|<command>`.
//!
//! - Scan: independent read-only checks in parallel ([`checks`]); quick = light checks only.
//! - Fix: `plan_fix` shows what will change and returns a token; `fix(id, token)` applies it.
//!   `fix` is also the shared entry for every fix id the crash KB returns: fixes another section
//!   owns come back as a route, the ones nothing can do safely as guidance.
//! - Cache levels never touch `data\game-storage`; the full reset is backed up and undoable.

pub mod cache;
pub mod checks;
pub mod config;
pub mod fixes;
pub mod integrity;
pub mod model;
pub mod probe;
pub mod rules;
pub mod service;
pub mod settings;

use std::sync::Arc;

use l911_core::{CoreExt, ErrorPayload, IpcResult};
use tauri::{
    plugin::{Builder, TauriPlugin},
    Emitter, Manager, Runtime, State,
};

use crate::model::{CacheInfo, CacheLevel, FixOutcome, FixPlan, RepairStatus, ScanKind, ScanReport};
use crate::service::RepairService;

pub type Service = Arc<RepairService>;

#[tauri::command]
fn ping() -> &'static str {
    "repair ok"
}

#[tauri::command]
fn status(svc: State<'_, Service>) -> RepairStatus {
    svc.status()
}

/// Light checks only (< 1 s); runs at start-up and before every join.
#[tauri::command]
async fn quick_scan(svc: State<'_, Service>) -> IpcResult<ScanReport> {
    Ok(svc.scan(ScanKind::Quick, None).await)
}

/// Every check, including hashing FiveM's files and the network. `endpoint` = a server for `net.loss`.
#[tauri::command]
async fn full_scan(svc: State<'_, Service>, endpoint: Option<String>) -> IpcResult<ScanReport> {
    Ok(svc.scan(ScanKind::Full, endpoint).await)
}

#[tauri::command]
fn last_scan(svc: State<'_, Service>) -> Option<ScanReport> {
    svc.last_scan()
}

/// What `fix_id` (or `all`) will change. Read-only; returns a token for `fix`.
#[tauri::command]
async fn plan_fix(svc: State<'_, Service>, fix_id: String) -> IpcResult<FixPlan> {
    svc.inner().plan(fix_id).await
}

/// Shared fix entry. Without a valid `token` a `run` fix changes nothing and returns `needs_confirm`
/// with its plan; `route` / `guidance` fixes answer directly.
#[tauri::command]
async fn fix(svc: State<'_, Service>, fix_id: String, token: Option<String>) -> IpcResult<FixOutcome> {
    svc.inner().fix(fix_id, token).await
}

#[tauri::command]
async fn fix_all(svc: State<'_, Service>, token: Option<String>) -> IpcResult<Vec<FixOutcome>> {
    svc.inner().fix_all(token).await
}

/// Cache sizes. `full` = also walk the big server caches (seconds); omitted = light folders only,
/// fast enough for the READY panel.
#[tauri::command]
async fn cache_info(svc: State<'_, Service>, full: Option<bool>) -> IpcResult<CacheInfo> {
    svc.cache_info(full.unwrap_or(false)).await
}

#[tauri::command]
async fn cache_clean(svc: State<'_, Service>, level: CacheLevel, token: Option<String>) -> IpcResult<FixOutcome> {
    let id = match level {
        CacheLevel::Light => "repair.cache_clean_light",
        CacheLevel::Full => "repair.cache_clean_full",
    };
    svc.inner().fix(id.into(), token).await
}

#[tauri::command]
async fn reset_everything(svc: State<'_, Service>, token: Option<String>) -> IpcResult<FixOutcome> {
    svc.inner().fix("repair.reset_everything".into(), token).await
}

/// Restores a backup this section took (undo of a fix or of the full reset).
#[tauri::command]
async fn undo(svc: State<'_, Service>, backup_id: String) -> IpcResult<FixOutcome> {
    svc.undo(backup_id).await
}

/// Opens one of the fixed links of `fixes::LINKS` (no free URL).
#[tauri::command]
fn open_link(link_id: String) -> IpcResult<()> {
    let target = fixes::link_target(&link_id).ok_or_else(|| ErrorPayload::new("repair.unknown_link", Some(link_id.clone())))?;
    #[cfg(windows)]
    {
        let spawn = if target.starts_with("https://") {
            std::process::Command::new("explorer.exe").arg(target).spawn()
        } else {
            let sys = std::env::var_os("SystemRoot").map(std::path::PathBuf::from).unwrap_or_else(|| "C:\\Windows".into());
            std::process::Command::new(sys.join("System32").join(target)).spawn()
        };
        spawn.map_err(|e| ErrorPayload::new("repair.open_failed", Some(e.to_string())))?;
    }
    #[cfg(not(windows))]
    let _ = target;
    Ok(())
}

pub fn ipc<R: Runtime>() -> tauri_specta::Builder<R> {
    tauri_specta::Builder::<R>::new()
        .plugin_name("l911-repair")
        .commands(tauri_specta::collect_commands![
            ping,
            status,
            quick_scan,
            full_scan,
            last_scan,
            plan_fix,
            fix,
            fix_all,
            cache_info,
            cache_clean,
            reset_everything,
            undo,
            open_link
        ])
        .disable_serde_phases()
        .dangerously_cast_bigints_to_number()
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("l911-repair")
        .invoke_handler(ipc::<R>().invoke_handler())
        .setup(|app, _api| {
            let Some(core) = app.try_core() else {
                tracing::warn!("repair: core not managed; section disabled");
                return Ok(());
            };
            core.settings.register::<settings::RepairSettings>();
            let rules = rules::ConflictRules::load(&core.dirs.root.join("rules").join("conflicting_software.json"));
            let handle = app.clone();
            let svc: Service = RepairService::new(
                core.clone(),
                Arc::new(probe::RealProbe),
                Arc::new(checks::RealNet::default()),
                rules,
                Arc::new(move |event: &str, payload: serde_json::Value| {
                    let _ = handle.emit(event, payload);
                }),
            );
            app.manage(svc.clone());
            core.preflight.register(Arc::new(service::CacheStep(core.clone())));

            let mut rx = core.events.subscribe();
            let s = svc.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    match rx.recv().await {
                        Ok(ev) => s.on_event(&ev),
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(_) => break,
                    }
                }
            });

            // SYSTEM.md 1.1: silent light scan at start-up.
            if svc.settings().scan_on_start {
                let s = svc.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                    let r = s.scan(ScanKind::Quick, None).await;
                    tracing::info!(errors = r.counts.error, warnings = r.counts.warning, ms = r.finished_at - r.started_at, "repair: start-up scan");
                });
            }
            Ok(())
        })
        .build()
}

#[cfg(test)]
mod ipc_bindings {
    #[test]
    fn ipc_bindings_up_to_date() {
        let target = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/features/repair/ipc.gen.ts");
        let tmp = tempfile::tempdir().unwrap();
        let fresh = tmp.path().join("ipc.gen.ts");
        super::ipc::<tauri::Wry>()
            .export(
                specta_typescript::Typescript::default().header("// @generated — L911_WRITE_BINDINGS=1 cargo test -p l911-repair ipc_bindings\n"),
                &fresh,
            )
            .unwrap();
        let fresh = std::fs::read_to_string(fresh).unwrap().replace("\r\n", "\n");
        if std::env::var_os("L911_WRITE_BINDINGS").is_some() {
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            std::fs::write(&target, &fresh).unwrap();
        } else {
            let old = std::fs::read_to_string(&target).unwrap_or_default().replace("\r\n", "\n");
            assert!(old == fresh, "stale bindings: L911_WRITE_BINDINGS=1 cargo test -p l911-repair ipc_bindings");
        }
    }
}
