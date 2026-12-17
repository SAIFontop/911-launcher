//! Section: stats (`docs/SYSTEM.md` 2.7). Commands: `plugin:l911-stats|<command>`.
//!
//! The section only listens (SYSTEM.md part 5): every core event goes through the [`recorder`]
//! into `stats.db` (`%LOCALAPPDATA%\911Launcher\db\stats.db`); the commands read aggregates.
//! Crash history recorded before stats existed comes from the crash section's public `list`
//! command, passed in by the UI ([`import_crashes`]). Everything stays on this PC; exports are
//! written to `%LOCALAPPDATA%\911Launcher\exports`, and `clear` deletes the recorded history.

pub mod aggregate;
pub mod db;
pub mod export;
pub mod model;
pub mod recorder;
pub mod service;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use l911_core::{now_ms, CoreExt, ErrorPayload, IpcResult};
use tauri::{
    plugin::{Builder, TauriPlugin},
    Emitter, Manager, Runtime, State,
};

use crate::model::{
    Bucket, BuildAgg, ClearReport, ConnectionImport, ConnectionImportReport, CrashImport, CrashesBreakdown, EventFilter, EventsPage, ExportFormat, ExportResult, ImportReport, PageReq, PerfPoint, Period,
    ServerAgg, Session, StatsRange, StatsStatus, Summary,
};
use crate::service::{StatsResult, StatsService};

/// UI event: sessions or crashes changed (a session opened/closed, a crash was recorded, import, clear).
pub const UI_UPDATED_EVENT: &str = "stats://updated";
/// How often an open session records that it is still going.
pub const HEARTBEAT: Duration = Duration::from_secs(30);
/// After a restart, how long to give the game watcher to re-announce a game that still runs.
pub const RECOVERY_WAIT: Duration = Duration::from_secs(15);

pub type Service = Arc<StatsService>;

/// Runs a db call off the main thread.
async fn blocking<T: Send + 'static>(svc: &Service, f: impl FnOnce(&StatsService) -> StatsResult<T> + Send + 'static) -> IpcResult<T> {
    let svc = svc.clone();
    tauri::async_runtime::spawn_blocking(move || f(&svc))
        .await
        .map_err(|e| ErrorPayload::new("stats.db", Some(e.to_string())))?
        .map_err(ErrorPayload::from)
}

#[tauri::command]
fn ping() -> &'static str {
    "stats ok"
}

#[tauri::command]
async fn status(svc: State<'_, Service>) -> IpcResult<StatsStatus> {
    blocking(&svc, |s| s.status(now_ms())).await
}

#[tauri::command]
async fn summary(svc: State<'_, Service>, range: StatsRange) -> IpcResult<Summary> {
    blocking(&svc, move |s| s.summary(range, now_ms())).await
}

/// Sessions of the window, newest first.
#[tauri::command]
async fn sessions(svc: State<'_, Service>, range: StatsRange) -> IpcResult<Vec<Session>> {
    blocking(&svc, move |s| s.sessions(range, now_ms())).await
}

#[tauri::command]
async fn by_server(svc: State<'_, Service>, range: StatsRange) -> IpcResult<Vec<ServerAgg>> {
    blocking(&svc, move |s| s.by_server(range, now_ms())).await
}

#[tauri::command]
async fn by_period(svc: State<'_, Service>, range: StatsRange, bucket: Bucket) -> IpcResult<Period> {
    blocking(&svc, move |s| s.by_period(range, bucket, now_ms())).await
}

#[tauri::command]
async fn by_build(svc: State<'_, Service>, range: StatsRange) -> IpcResult<Vec<BuildAgg>> {
    blocking(&svc, move |s| s.by_build(range, now_ms())).await
}

#[tauri::command]
async fn crashes_breakdown(svc: State<'_, Service>, range: StatsRange) -> IpcResult<CrashesBreakdown> {
    blocking(&svc, move |s| s.crashes_breakdown(range, now_ms())).await
}

#[tauri::command]
async fn perf_trend(svc: State<'_, Service>, range: StatsRange) -> IpcResult<Vec<PerfPoint>> {
    blocking(&svc, move |s| s.perf_trend(range, now_ms())).await
}

/// The event log, newest first.
#[tauri::command]
async fn events(svc: State<'_, Service>, filter: EventFilter, page: PageReq) -> IpcResult<EventsPage> {
    blocking(&svc, move |s| s.events(&filter, page)).await
}

/// Crash history from the crash section (`plugin:l911-crash|list`), read-only on its side.
#[tauri::command]
async fn import_crashes(svc: State<'_, Service>, items: Vec<CrashImport>) -> IpcResult<ImportReport> {
    blocking(&svc, move |s| s.import_crashes(&items, now_ms())).await
}

/// Play history backfilled from the servers section (`plugin:l911-servers|connections`).
#[tauri::command]
async fn import_connections(svc: State<'_, Service>, items: Vec<ConnectionImport>) -> IpcResult<ConnectionImportReport> {
    blocking(&svc, move |s| s.import_connections(&items, now_ms())).await
}

#[tauri::command]
async fn export(svc: State<'_, Service>, format: ExportFormat, range: StatsRange) -> IpcResult<ExportResult> {
    blocking(&svc, move |s| s.export(format, range, now_ms())).await
}

/// Show an export in Explorer. Only files inside the exports folder are accepted.
#[tauri::command]
fn reveal_export(svc: State<'_, Service>, path: String) -> IpcResult<()> {
    let p = PathBuf::from(&path);
    let inside = p.canonicalize().ok().zip(svc.exports_dir.canonicalize().ok()).is_some_and(|(p, dir)| p.starts_with(dir));
    if !inside || !p.is_file() {
        return Err(ErrorPayload::new("stats.export", Some("not an export".into())));
    }
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer").arg(format!("/select,{}", p.display())).spawn();
    }
    Ok(())
}

/// Deletes every recorded session, event and stats crash record (the UI asks for confirmation).
#[tauri::command]
async fn clear(svc: State<'_, Service>) -> IpcResult<ClearReport> {
    blocking(&svc, |s| s.clear(now_ms())).await
}

pub fn ipc<R: Runtime>() -> tauri_specta::Builder<R> {
    tauri_specta::Builder::<R>::new()
        .plugin_name("l911-stats")
        .commands(tauri_specta::collect_commands![
            ping,
            status,
            summary,
            sessions,
            by_server,
            by_period,
            by_build,
            crashes_breakdown,
            perf_trend,
            events,
            import_crashes,
            import_connections,
            export,
            reveal_export,
            clear
        ])
        .disable_serde_phases()
        .dangerously_cast_bigints_to_number()
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("l911-stats")
        .invoke_handler(ipc::<R>().invoke_handler())
        .setup(|app, _api| {
            let Some(core) = app.try_core() else {
                tracing::warn!("stats: core not managed; section disabled");
                return Ok(());
            };
            let db = db::Db::open(&core.dirs.db_file("stats")).map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?;
            let handle = app.clone();
            let svc: Service = Arc::new(
                StatsService::new(
                    db,
                    core.dirs.root.join("exports"),
                    Box::new(move || {
                        let _ = handle.emit(UI_UPDATED_EVENT, ());
                    }),
                    now_ms(),
                )
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?,
            );
            app.manage(svc.clone());

            // Subscribe now: core services (game watcher, log tailer…) start after every plugin's setup.
            let mut rx = core.events.subscribe();
            let s = svc.clone();
            s.set_recording(true);
            tauri::async_runtime::spawn(async move {
                loop {
                    match rx.recv().await {
                        Ok(ev) => {
                            let s = s.clone();
                            // SQLite writes off the async workers.
                            let _ = tauri::async_runtime::spawn_blocking(move || s.on_event(&ev, now_ms())).await;
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                            tracing::warn!(missed = n, "stats: event bus lagged");
                            continue;
                        }
                        Err(_) => break,
                    }
                }
                s.set_recording(false);
            });

            let s = svc.clone();
            tauri::async_runtime::spawn(async move {
                let mut t = tokio::time::interval(HEARTBEAT);
                t.tick().await;
                loop {
                    t.tick().await;
                    let s = s.clone();
                    let _ = tauri::async_runtime::spawn_blocking(move || s.tick(now_ms())).await;
                }
            });

            if svc.is_recovering() {
                let s = svc.clone();
                let c = core.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(RECOVERY_WAIT).await;
                    let pid = c.game.status().game_pid;
                    let _ = tauri::async_runtime::spawn_blocking(move || s.recover_check(pid)).await;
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
        let target = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/features/stats/ipc.gen.ts");
        let tmp = tempfile::tempdir().unwrap();
        let fresh = tmp.path().join("ipc.gen.ts");
        super::ipc::<tauri::Wry>()
            .export(
                specta_typescript::Typescript::default().header("// @generated — L911_WRITE_BINDINGS=1 cargo test -p l911-stats ipc_bindings\n"),
                &fresh,
            )
            .unwrap();
        let fresh = std::fs::read_to_string(fresh).unwrap().replace("\r\n", "\n");
        if std::env::var_os("L911_WRITE_BINDINGS").is_some() {
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            std::fs::write(&target, &fresh).unwrap();
        } else {
            let old = std::fs::read_to_string(&target).unwrap_or_default().replace("\r\n", "\n");
            assert!(old == fresh, "stale bindings: L911_WRITE_BINDINGS=1 cargo test -p l911-stats ipc_bindings");
        }
    }
}
