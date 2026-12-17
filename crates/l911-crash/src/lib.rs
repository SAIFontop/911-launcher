//! Section: crash (`docs/SYSTEM.md` 2.5). Commands: `plugin:l911-crash|<command>`.
//!
//! Pipeline: watcher / initial scan → [`analyzer`] (minidump, FiveM metadata, log tail, Event Log,
//! KB, patterns) → `crash.db` → `CrashDetected` + UI event `crash://updated`.
//! Everything under FiveM's folders is read-only; the only files written are `crash.db` and
//! exports under `%LOCALAPPDATA%\911Launcher\exports`.

pub mod analyzer;
pub mod context;
pub mod db;
pub mod dump;
pub mod eventlog;
pub mod export;
pub mod fivem;
pub mod gamelog;
pub mod kb;
pub mod logs;
pub mod model;
pub mod modules;
pub mod patterns;
pub mod service;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use l911_core::{CoreExt, ErrorPayload, IpcResult};
use tauri::{
    plugin::{Builder, TauriPlugin},
    Emitter, Manager, Runtime, State,
};

use crate::model::{CrashRange, CrashReport, CrashStatus, CrashSummary, ExportResult, Pattern};
use crate::service::CrashService;

/// UI event: a crash was added or re-analysed (payload: crash id).
pub const UI_UPDATED_EVENT: &str = "crash://updated";

/// The knowledge base shipped with this build.
pub const BUNDLED_KB: &str = include_str!("../../../rules/crash_kb.json");

pub type Service = Arc<CrashService>;

/// Bundled KB, overridden by `<app data>\rules\crash_kb.json` when that file exists and is valid
/// (rule updates without an app update, SYSTEM.md part 3).
pub fn load_kb(override_path: &std::path::Path) -> (kb::KnowledgeBase, Option<String>) {
    let bundled = kb::KnowledgeBase::parse(BUNDLED_KB).expect("bundled crash_kb.json is valid (tested)");
    match std::fs::read_to_string(override_path) {
        Ok(text) => match kb::KnowledgeBase::parse(&text) {
            Ok(kb) if kb.version >= bundled.version => (kb, None),
            Ok(_) => (bundled, None),
            Err(e) => (bundled, Some(e)),
        },
        Err(_) => (bundled, None),
    }
}

fn err(code: &str, detail: impl Into<String>) -> ErrorPayload {
    ErrorPayload::new(code, Some(detail.into()))
}

#[tauri::command]
fn ping() -> &'static str {
    "crash ok"
}

#[tauri::command]
fn status(svc: State<'_, Service>) -> CrashStatus {
    svc.status()
}

#[tauri::command]
fn list(svc: State<'_, Service>, range: CrashRange) -> IpcResult<Vec<CrashSummary>> {
    svc.list(range.since(l911_core::now_ms())).map_err(|e| err("crash.db", e))
}

#[tauri::command]
fn get(svc: State<'_, Service>, id: String) -> IpcResult<CrashReport> {
    svc.get(&id).map_err(|e| err("crash.db", e))?.map(|c| c.report).ok_or_else(|| err("crash.not_found", id))
}

#[tauri::command]
async fn reanalyze(svc: State<'_, Service>, id: String) -> IpcResult<CrashReport> {
    svc.reanalyze(&id).await.map_err(|code| ErrorPayload::new(code, Some(id)))
}

#[tauri::command]
fn patterns(svc: State<'_, Service>) -> Vec<Pattern> {
    svc.patterns()
}

#[tauri::command]
async fn export(svc: State<'_, Service>, id: String, include_dump: bool) -> IpcResult<ExportResult> {
    let stored = svc.get(&id).map_err(|e| err("crash.db", e))?.ok_or_else(|| err("crash.not_found", id.clone()))?;
    if include_dump && !std::path::Path::new(&stored.dump_path).is_file() {
        return Err(err("crash.dump_missing", id));
    }
    let out = svc.exports_dir.clone();
    let path = tauri::async_runtime::spawn_blocking(move || export::export(&stored.report, std::path::Path::new(&stored.dump_path), include_dump, &out))
        .await
        .map_err(|e| err("crash.export", e.to_string()))?
        .map_err(|e| err("crash.export", e.to_string()))?;
    let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    Ok(ExportResult { path: path.to_string_lossy().to_string(), bytes: bytes as f64, included_dump: include_dump })
}

/// Show an exported zip in Explorer. Only paths inside the exports folder are accepted.
#[tauri::command]
fn reveal_export(svc: State<'_, Service>, path: String) -> IpcResult<()> {
    let p = PathBuf::from(&path);
    let inside = p.canonicalize().ok().zip(svc.exports_dir.canonicalize().ok()).is_some_and(|(p, dir)| p.starts_with(dir));
    if !inside || !p.is_file() {
        return Err(err("crash.export", "not an export"));
    }
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer").arg(format!("/select,{}", p.display())).spawn();
    }
    Ok(())
}

pub fn ipc<R: Runtime>() -> tauri_specta::Builder<R> {
    tauri_specta::Builder::<R>::new()
        .plugin_name("l911-crash")
        .commands(tauri_specta::collect_commands![ping, status, list, get, reanalyze, patterns, export, reveal_export])
        .disable_serde_phases()
        .dangerously_cast_bigints_to_number()
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("l911-crash")
        .invoke_handler(ipc::<R>().invoke_handler())
        .setup(|app, _api| {
            let Some(core) = app.try_core() else {
                tracing::warn!("crash: core not managed; section disabled");
                return Ok(());
            };
            let (kb, kb_error) = load_kb(&core.dirs.root.join("rules").join("crash_kb.json"));
            if let Some(e) = &kb_error {
                tracing::warn!(error = %e, "crash: invalid rules override, using bundled KB");
            }
            let db = db::Db::open(&core.dirs.db_file("crash")).map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?;
            let handle = app.clone();
            let svc: Service = Arc::new(CrashService::new(
                db,
                kb,
                kb_error,
                core.events.clone(),
                core.dirs.root.join("exports"),
                Box::new(move |id| {
                    let _ = handle.emit(UI_UPDATED_EVENT, id.to_string());
                }),
            ));
            app.manage(svc.clone());

            // Correlation: subscribe now so no event after setup is missed.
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

            // Find FiveM (core discovers paths when its services start), scan, then watch.
            let s = svc.clone();
            let c = core.clone();
            l911_core::services::spawn_supervised("crash_watcher", core.events.clone(), move || {
                let svc = s.clone();
                let core = c.clone();
                async move {
                    let mut wait = Duration::from_secs(1);
                    let paths = loop {
                        if let Ok(p) = core.paths() {
                            break p;
                        }
                        tokio::time::sleep(wait).await;
                        wait = (wait * 2).min(Duration::from_secs(30));
                    };
                    svc.set_sources(analyzer::Sources::from_fivem_app(&paths.fivem_app));
                    let n = svc.initial_scan().await;
                    tracing::info!(new = n, "crash: initial scan done");
                    svc.watch().await;
                }
            });
            Ok(())
        })
        .build()
}

#[cfg(test)]
mod ipc_bindings {
    #[test]
    fn ipc_bindings_up_to_date() {
        let target = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/features/crashes/ipc.gen.ts");
        let tmp = tempfile::tempdir().unwrap();
        let fresh = tmp.path().join("ipc.gen.ts");
        super::ipc::<tauri::Wry>()
            .export(
                specta_typescript::Typescript::default().header("// @generated — L911_WRITE_BINDINGS=1 cargo test -p l911-crash ipc_bindings\n"),
                &fresh,
            )
            .unwrap();
        let fresh = std::fs::read_to_string(fresh).unwrap().replace("\r\n", "\n");
        if std::env::var_os("L911_WRITE_BINDINGS").is_some() {
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            std::fs::write(&target, &fresh).unwrap();
        } else {
            let old = std::fs::read_to_string(&target).unwrap_or_default().replace("\r\n", "\n");
            assert!(old == fresh, "stale bindings: L911_WRITE_BINDINGS=1 cargo test -p l911-crash ipc_bindings");
        }
    }

    #[test]
    fn bundled_kb_is_valid() {
        let kb = super::kb::KnowledgeBase::parse(super::BUNDLED_KB).unwrap();
        assert!(kb.entries.len() >= 10);
        for e in &kb.entries {
            assert!(!e.evidence.trim().is_empty(), "{}: every entry says what it matches and why", e.id);
            assert!(!e.sources.is_empty(), "{}: sources", e.id);
            assert!(!e.require.is_empty(), "{}: a rule needs at least one required kind", e.id);
            for l in ["en", "ar"] {
                let t = &e.text[l];
                assert!(!t.title.trim().is_empty() && !t.cause.trim().is_empty(), "{}: {l} text", e.id);
            }
        }
    }
}
