//! Section: files (SYSTEM.md 2.2). UI: `ui/src/features/files`.
//! Commands are called from the UI as `plugin:l911-files|<command>` (typed: `ipc.gen.ts`).
//!
//! Other sections reach the GTA formats sidecar through [`sidecar::Sidecar`]
//! (`app.state::<FilesState>().sidecar`), see `sidecars/gtaformats/PROTOCOL.md` §7.

pub mod error;
pub mod index;
pub mod roots;
pub mod schema;
pub mod service;
pub mod sidecar;
pub mod text;
pub mod validate;
pub mod visual;
pub mod watch;

use error::FilesError;
use index::{BaselineInfo, FileStatus};
use l911_core::backup::{BackupSummary, RestoreReport};
use l911_core::{CoreExt, IpcResult};
use service::{DiffResult, FilesService, Overview, SchemaBundle, TextDoc, TreeNode, VisualDoc, WriteResult};
use sidecar::{RpfExtracted, RpfListing};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{
    plugin::{Builder, TauriPlugin},
    Manager, Runtime, State,
};
use validate::ValidationReport;
use visual::{VisualChange, VisualKind};
use watch::WatchPage;

/// Managed state of this plugin.
pub type FilesState = Arc<FilesService>;

/// Runs blocking section work off the async runtime.
async fn blocking<T: Send + 'static>(svc: &FilesState, f: impl FnOnce(&FilesService) -> Result<T, FilesError> + Send + 'static) -> IpcResult<T> {
    let svc = svc.clone();
    tokio::task::spawn_blocking(move || f(&svc))
        .await
        .map_err(|e| l911_core::ErrorPayload::new("files.internal", Some(e.to_string())))?
        .map_err(Into::into)
}

#[tauri::command]
fn ping() -> &'static str {
    "files ok"
}

/// Roots, baseline, state counts, sidecar and watcher status.
#[tauri::command]
async fn overview(files: State<'_, FilesState>) -> IpcResult<Overview> {
    Ok(files.overview().await)
}

/// `root: null` → the roots; otherwise the children of that folder.
#[tauri::command]
async fn tree(files: State<'_, FilesState>, root: Option<String>) -> IpcResult<Vec<TreeNode>> {
    blocking(&files, move |s| s.tree(root.as_deref().map(std::path::Path::new))).await
}

#[tauri::command]
async fn status(files: State<'_, FilesState>, path: String) -> IpcResult<FileStatus> {
    blocking(&files, move |s| s.status(&PathBuf::from(path))).await
}

#[tauri::command]
async fn read(files: State<'_, FilesState>, path: String) -> IpcResult<TextDoc> {
    blocking(&files, move |s| s.read(&PathBuf::from(path))).await
}

#[tauri::command]
async fn validate(files: State<'_, FilesState>, path: String, content: String) -> IpcResult<ValidationReport> {
    blocking(&files, move |s| s.validate(&PathBuf::from(path), &content)).await
}

/// Validate → backup → atomic write → verify. `force` saves despite errors; `base_hash` (from
/// `read`) refuses to overwrite a file that changed on disk meanwhile.
#[tauri::command]
async fn write(files: State<'_, FilesState>, path: String, content: String, force: bool, base_hash: Option<String>) -> IpcResult<WriteResult> {
    blocking(&files, move |s| s.write(&PathBuf::from(path), &content, force, base_hash.as_deref())).await
}

#[tauri::command]
async fn visual_get(files: State<'_, FilesState>, file: VisualKind) -> IpcResult<VisualDoc> {
    blocking(&files, move |s| s.visual_get(file)).await
}

#[tauri::command]
async fn visual_set(files: State<'_, FilesState>, file: VisualKind, changes: Vec<VisualChange>, base_hash: Option<String>) -> IpcResult<VisualDoc> {
    blocking(&files, move |s| s.visual_set(file, &changes, base_hash.as_deref())).await
}

/// Copies the game's original `visualsettings.dat` into `citizen\common\data` (with a backup).
#[tauri::command]
async fn visual_create(files: State<'_, FilesState>, file: VisualKind) -> IpcResult<VisualDoc> {
    Ok(files.visual_create(file).await?)
}

#[tauri::command]
fn visual_schema(files: State<'_, FilesState>) -> SchemaBundle {
    files.schema_bundle()
}

#[tauri::command]
async fn backups(files: State<'_, FilesState>, path: Option<String>) -> IpcResult<Vec<BackupSummary>> {
    blocking(&files, move |s| s.backups(path.as_deref().map(std::path::Path::new))).await
}

#[tauri::command]
async fn diff(files: State<'_, FilesState>, backup_id: String, path: String) -> IpcResult<DiffResult> {
    blocking(&files, move |s| s.diff(&backup_id, &PathBuf::from(path))).await
}

#[tauri::command]
async fn restore(files: State<'_, FilesState>, backup_id: String, paths: Option<Vec<String>>) -> IpcResult<RestoreReport> {
    blocking(&files, move |s| s.restore(&backup_id, paths.map(|v| v.into_iter().map(PathBuf::from).collect()))).await
}

#[tauri::command]
async fn baseline_create(files: State<'_, FilesState>) -> IpcResult<BaselineInfo> {
    blocking(&files, |s| s.baseline_create()).await
}

/// "Not now" on the first-run question; it is not asked again.
#[tauri::command]
async fn baseline_dismiss(files: State<'_, FilesState>) -> IpcResult<BaselineInfo> {
    blocking(&files, |s| s.baseline_dismiss()).await
}

#[tauri::command]
async fn rpf_list(files: State<'_, FilesState>, path: String) -> IpcResult<RpfListing> {
    Ok(files.rpf_list(&PathBuf::from(path)).await?)
}

/// Extracts one entry into the app cache and returns where.
#[tauri::command]
async fn rpf_extract(files: State<'_, FilesState>, path: String, entry: String) -> IpcResult<RpfExtracted> {
    Ok(files.rpf_extract(&PathBuf::from(path), &entry).await?)
}

/// Opens a text entry of an archive read-only.
#[tauri::command]
async fn rpf_read_text(files: State<'_, FilesState>, path: String, entry: String) -> IpcResult<TextDoc> {
    Ok(files.rpf_read_text(&PathBuf::from(path), &entry).await?)
}

/// Changes seen by the watcher after `since` (0 = everything kept, newest 500).
#[tauri::command]
fn watch_events(files: State<'_, FilesState>, since: u64) -> WatchPage {
    files.watch_events(since)
}

/// Re-walks the tracked folders and recomputes every state.
#[tauri::command]
async fn rescan(files: State<'_, FilesState>) -> IpcResult<index::ScanSummary> {
    blocking(&files, |s| {
        s.refresh_roots();
        s.index.scan()
    })
    .await
}

pub fn ipc<R: Runtime>() -> tauri_specta::Builder<R> {
    tauri_specta::Builder::<R>::new()
        .plugin_name("l911-files")
        .commands(tauri_specta::collect_commands![
            ping,
            overview,
            tree,
            status,
            read,
            validate,
            write,
            visual_get,
            visual_set,
            visual_create,
            visual_schema,
            backups,
            diff,
            restore,
            baseline_create,
            baseline_dismiss,
            rpf_list,
            rpf_extract,
            rpf_read_text,
            watch_events,
            rescan,
        ])
        .disable_serde_phases()
        .dangerously_cast_bigints_to_number()
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("l911-files")
        .invoke_handler(ipc::<R>().invoke_handler())
        .setup(|app, _api| {
            let Some(core) = app.try_core() else {
                tracing::error!("l911-files: core is not managed; section disabled");
                return Ok(());
            };
            let svc = FilesService::new(core)?;
            app.manage(svc.clone());
            // Plugin setup runs inside the Tauri async runtime context.
            tauri::async_runtime::spawn(async move { svc.start() });
            Ok(())
        })
        .build()
}

#[cfg(test)]
mod ipc_bindings {
    #[test]
    fn ipc_bindings_up_to_date() {
        let target = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/features/files/ipc.gen.ts");
        let tmp = tempfile::tempdir().unwrap();
        let fresh = tmp.path().join("ipc.gen.ts");
        super::ipc::<tauri::test::MockRuntime>()
            .export(
                specta_typescript::Typescript::default().header("// @generated — L911_WRITE_BINDINGS=1 cargo test -p l911-files ipc_bindings\n"),
                &fresh,
            )
            .unwrap();
        let fresh = std::fs::read_to_string(fresh).unwrap().replace("\r\n", "\n");
        if std::env::var_os("L911_WRITE_BINDINGS").is_some() {
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            std::fs::write(&target, &fresh).unwrap();
        } else {
            let old = std::fs::read_to_string(&target).unwrap_or_default().replace("\r\n", "\n");
            assert!(old == fresh, "stale bindings: L911_WRITE_BINDINGS=1 cargo test -p l911-files ipc_bindings");
        }
    }
}
