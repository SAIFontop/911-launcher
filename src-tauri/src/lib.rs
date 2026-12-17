//! App entry (SYSTEM.md 1.1). Every section is a Tauri plugin registered here once; sections never
//! edit this file.
//!
//! Order matters:
//! 1. single-instance (must be the first plugin),
//! 2. `manage(Arc<Core>)` — **before** the section plugins, so each plugin's `setup` can call
//!    `app.core()` (verified by `tests/app.rs::core_reachable_from_plugin_setup`),
//! 3. window-state + the seven section plugins,
//! 4. app `setup`: event forwarder, journal recovery (all plugins have registered their undo
//!    handlers by now), then background services.

pub mod about;
pub mod commands;
pub mod ipc;
pub mod tray;
pub mod update;

use l911_core::tauri_glue::spawn_event_forwarder;
use l911_core::{Core, CoreConfig, CoreExt};
use std::sync::Arc;
use std::time::Duration;
use tauri::{Emitter, Runtime};

/// Wires core, plugins, commands and startup work onto any builder (real or mock runtime).
pub fn configure<R: Runtime>(builder: tauri::Builder<R>, core: Arc<Core>) -> tauri::Builder<R> {
    let ipc = ipc::builder::<R>();
    builder
        .manage(core)
        .plugin(tauri_plugin_window_state::Builder::default().build())
        // Rust-side only (About links, `about::app_open_link`): no opener permission is granted to the UI.
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(l911_servers::init())
        .plugin(l911_files::init())
        .plugin(l911_mods::init())
        .plugin(l911_repair::init())
        .plugin(l911_crash::init())
        .plugin(l911_perf::init())
        .plugin(l911_stats::init())
        .invoke_handler(ipc.invoke_handler())
        .setup(|app| {
            let core = app.core();
            spawn_event_forwarder(app.handle().clone(), &core);
            tauri::async_runtime::spawn(async move {
                let r = core.recover().await;
                if r.reverted > 0 || !r.failed.is_empty() {
                    tracing::info!(reverted = r.reverted, failed = r.failed.len(), "journal recovery");
                }
                core.start_services();
            });
            Ok(())
        })
}

pub fn run() {
    let cfg = CoreConfig::production().expect("LOCALAPPDATA is not set");
    let _log = l911_core::logging::init_logging(&cfg.dirs.logs).ok().flatten();
    tracing::info!(version = l911_core::VERSION, "911 Launcher starting");
    let core = Core::new(cfg).expect("core initialisation failed");

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            tray::show_main(app);
            let _ = app.emit(ipc::UI_SECOND_INSTANCE_EVENT, argv);
        }))
        // Production only: the mock-runtime tests run without it (update checks report `disabled`).
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(update::UpdaterEnabled);

    let core_w = core.clone();
    let app = configure(builder, core.clone())
        .on_window_event(move |window, event| tray::on_window_event(&core_w, window, event))
        .build(tauri::generate_context!())
        .expect("error while building 911 Launcher");
    tray::install(app.handle(), &core);
    update::spawn_background_checks(app.handle().clone());

    app.run(move |_app, event| {
        if let tauri::RunEvent::Exit = event {
            // Shutdown (SYSTEM.md 1.1): undo temporary changes, stop the helper; 3 s budget.
            let core = core.clone();
            let _ = tauri::async_runtime::block_on(async move {
                tokio::time::timeout(Duration::from_secs(3), core.shutdown()).await
            });
            tracing::info!("911 Launcher stopped");
        }
    });
}
