//! Section: servers. Spec: docs/SYSTEM.md 2.1 (+ 1.5 preflight step 20, 1.7 events).
//! UI: ui/src/features/servers. Commands are called as `plugin:l911-servers|<command>`;
//! typed bindings live in `ui/src/features/servers/ipc.gen.ts` (see `ipc_bindings` test).
//!
//! Hard rule: an address hidden behind a relay/proxy is never revealed. The app shows only what
//! the API announces or what this client actually connected to (CitizenFX log).

pub mod api;
pub mod changes;
pub mod classify;
pub mod connections;
pub mod db;
pub mod geo;
pub mod history;
pub mod index;
pub mod logs;
pub mod model;
pub mod ping;
pub mod resources;
pub mod rules;
pub mod service;
pub mod stream;
pub mod text;

use l911_core::preflight::PreflightReport;
use l911_core::{CoreExt, IpcResult};
use model::*;
use service::{Emitter, ServerStatusStep, Servers};
use std::sync::Arc;
use tauri::plugin::{Builder, TauriPlugin};
use tauri::{Emitter as _, Manager, Runtime, State};

pub use service::Servers as ServersService;

type Svc<'a> = State<'a, Arc<Servers>>;

#[tauri::command]
fn ping() -> &'static str {
    "servers ok"
}

/// Search the in-memory index (30k servers < 50 ms).
#[tauri::command]
fn list(svc: Svc<'_>, query: String, filters: ListFilters, sort: SortKey, page: PageReq) -> ListResult {
    svc.ui_request();
    svc.list(&query, &filters, sort, page)
}

#[tauri::command]
fn facets(svc: Svc<'_>) -> Facets {
    svc.ui_request();
    svc.facets()
}

/// Full details (single-server API, cached 60 s) + TCP ping when the address is known.
#[tauri::command]
async fn get(svc: Svc<'_>, key: String) -> IpcResult<ServerView> {
    svc.ui_request();
    svc.get(&key).await
}

/// Index/stored data for several keys at once (no network).
#[tauri::command]
fn summaries(svc: Svc<'_>, keys: Vec<String>) -> IpcResult<Vec<ServerView>> {
    svc.ui_request();
    svc.summaries(&keys)
}

#[tauri::command]
async fn live(svc: Svc<'_>, key: String) -> IpcResult<LiveInfo> {
    svc.live(&key).await
}

/// Player list for the drawer. Names are shown, never stored.
#[tauri::command]
async fn players(svc: Svc<'_>, key: String) -> IpcResult<Vec<PlayerInfo>> {
    svc.players(&key).await
}

#[tauri::command]
async fn resources(svc: Svc<'_>, key: String) -> IpcResult<ResourcesView> {
    svc.resources(&key).await
}

#[tauri::command]
fn history(svc: Svc<'_>, key: String, range: HistoryRange) -> IpcResult<HistoryView> {
    svc.history(&key, range)
}

#[tauri::command]
fn changes(svc: Svc<'_>, key: String) -> IpcResult<Vec<ServerChange>> {
    svc.changes(&key)
}

#[tauri::command]
fn favorites(svc: Svc<'_>) -> IpcResult<Vec<FavoriteView>> {
    svc.ui_request();
    svc.favorites()
}

#[tauri::command]
async fn favorite_add(svc: Svc<'_>, key: String) -> IpcResult<Vec<FavoriteView>> {
    svc.inner().favorite_add(&key).await
}

#[tauri::command]
fn favorite_remove(svc: Svc<'_>, key: String) -> IpcResult<Vec<FavoriteView>> {
    svc.favorite_remove(&key)
}

#[tauri::command]
fn favorite_reorder(svc: Svc<'_>, keys: Vec<String>) -> IpcResult<Vec<FavoriteView>> {
    svc.favorite_reorder(&keys)
}

#[tauri::command]
fn favorite_set_profile(svc: Svc<'_>, key: String, profile_id: Option<String>) -> IpcResult<Vec<FavoriteView>> {
    svc.favorite_set_profile(&key, profile_id.as_deref())
}

/// Wait for a free slot, then join (SYSTEM.md 2.1.8).
#[tauri::command]
fn queue_start(svc: Svc<'_>, key: String) -> IpcResult<QueueStatus> {
    svc.inner().queue_start(&key)
}

#[tauri::command]
fn queue_cancel(svc: Svc<'_>) -> Option<QueueStatus> {
    svc.queue_cancel()
}

#[tauri::command]
fn queue_status(svc: Svc<'_>) -> Option<QueueStatus> {
    svc.queue_status()
}

/// Join through the core preflight (`core.join`) with this server's target.
#[tauri::command]
async fn join(svc: Svc<'_>, key: String, allow_running: bool) -> IpcResult<PreflightReport> {
    svc.join(&key, allow_running).await
}

/// The target `join` would use: an announced `ip:port`, else `cfx.re/join/<key>`.
#[tauri::command]
fn join_target(svc: Svc<'_>, key: String) -> IpcResult<String> {
    svc.join_target(&key)
}

#[tauri::command]
async fn compare(svc: Svc<'_>, a: String, b: String) -> IpcResult<CompareView> {
    svc.compare(&a, &b).await
}

/// Re-downloads the master list now (one stream request; refused while one is running).
#[tauri::command]
async fn refresh_all(svc: Svc<'_>) -> IpcResult<RefreshReport> {
    svc.inner().refresh_list().await
}

#[tauri::command]
fn status(svc: Svc<'_>) -> ServersStatus {
    svc.ui_request();
    svc.status()
}

#[tauri::command]
fn connection(svc: Svc<'_>) -> Option<ConnectionInfo> {
    svc.connection()
}

/// Connection history overlapping `[since, until]` (Unix ms), oldest first: live rows and the
/// CitizenFX logs FiveM wrote before. Public for other sections (stats backfills from it).
#[tauri::command]
fn connections(svc: Svc<'_>, since: i64, until: i64) -> IpcResult<Vec<ConnectionRecord>> {
    svc.connections(since, until)
}

/// Latency to one server, ms: the live measurement while connected to it, else a TCP ping.
#[tauri::command]
async fn latency(svc: Svc<'_>, key: String) -> IpcResult<Option<u32>> {
    svc.latency(&key).await
}

pub fn ipc<R: Runtime>() -> tauri_specta::Builder<R> {
    tauri_specta::Builder::<R>::new()
        .plugin_name("l911-servers")
        .commands(tauri_specta::collect_commands![
            ping,
            list,
            facets,
            get,
            summaries,
            live,
            players,
            resources,
            history,
            changes,
            favorites,
            favorite_add,
            favorite_remove,
            favorite_reorder,
            favorite_set_profile,
            queue_start,
            queue_cancel,
            queue_status,
            join,
            join_target,
            compare,
            refresh_all,
            status,
            connection,
            connections,
            latency,
        ])
        .disable_serde_phases()
        .dangerously_cast_bigints_to_number()
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    let ipc = ipc::<R>();
    Builder::new("l911-servers")
        .invoke_handler(ipc.invoke_handler())
        .setup(|app, _api| {
            let core = app.core();
            let handle = app.clone();
            let emit: Emitter = Arc::new(move |event, payload| {
                if let Err(e) = handle.emit(event, payload) {
                    tracing::debug!(%e, event, "servers ui event not delivered");
                }
            });
            let servers = Servers::new(core.clone(), api::API_BASE, emit).map_err(|e| format!("{}: {:?}", e.code, e.detail))?;
            core.preflight.register(Arc::new(ServerStatusStep(Arc::downgrade(&servers))));
            // Loads the cached list at once; the first network refresh waits for the UI's first request.
            servers.start();
            app.manage(servers);
            Ok(())
        })
        .build()
}

#[cfg(test)]
mod tests {
    /// Regenerate with `L911_WRITE_BINDINGS=1 cargo test -p l911-servers ipc_bindings`.
    #[test]
    fn ipc_bindings() {
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/features/servers/ipc.gen.ts");
        let tmp = tempfile::tempdir().unwrap();
        let gen = tmp.path().join("ipc.gen.ts");
        super::ipc::<tauri::test::MockRuntime>()
            .export(specta_typescript::Typescript::default(), &gen)
            .unwrap();
        let fresh = std::fs::read_to_string(&gen).unwrap();
        assert!(fresh.contains("\"plugin:l911-servers|list\""));
        if std::env::var("L911_WRITE_BINDINGS").as_deref() == Ok("1") {
            std::fs::create_dir_all(out.parent().unwrap()).unwrap();
            std::fs::write(&out, fresh.replace("\r\n", "\n")).unwrap();
        } else {
            let current = std::fs::read_to_string(&out).unwrap_or_default();
            assert_eq!(current.replace("\r\n", "\n"), fresh.replace("\r\n", "\n"), "ipc.gen.ts is stale: run with L911_WRITE_BINDINGS=1");
        }
    }
}
