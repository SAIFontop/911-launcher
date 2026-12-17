//! Tray icon (SYSTEM.md 1.1): the launcher can keep watching the game, sessions and crashes in the
//! background. Left click shows the window; the menu has Open / Quit.
//!
//! With `run_in_tray = true` (`settings/app.json`), closing the main window hides it instead of
//! quitting; "Quit" in the tray menu always quits (and runs the normal shutdown).

use l911_core::Core;
use std::sync::Arc;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Runtime, Window, WindowEvent};

const MENU_OPEN: &str = "tray.open";
const MENU_QUIT: &str = "tray.quit";

/// Labels in the UI language (`settings/app.json` → `language`).
fn labels(language: &str) -> (&'static str, &'static str, &'static str) {
    if language == "ar" {
        ("فتح 911 Launcher", "خروج", "911 Launcher")
    } else {
        ("Open 911 Launcher", "Quit", "911 Launcher")
    }
}

pub fn show_main<R: Runtime>(app: &AppHandle<R>) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Builds the tray icon. Errors are logged, never fatal (the app works without a tray).
pub fn install<R: Runtime>(app: &AppHandle<R>, core: &Arc<Core>) {
    let (open, quit, tooltip) = labels(&core.app_settings().language);
    let built = (|| -> tauri::Result<()> {
        let menu = Menu::with_items(
            app,
            &[&MenuItem::with_id(app, MENU_OPEN, open, true, None::<&str>)?, &MenuItem::with_id(app, MENU_QUIT, quit, true, None::<&str>)?],
        )?;
        let mut tray = TrayIconBuilder::with_id("main")
            .tooltip(tooltip)
            .menu(&menu)
            .show_menu_on_left_click(false)
            .on_menu_event(|app, event| match event.id().as_ref() {
                MENU_OPEN => show_main(app),
                MENU_QUIT => app.exit(0),
                _ => {}
            })
            .on_tray_icon_event(|tray, event| {
                if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                    show_main(tray.app_handle());
                }
            });
        if let Some(icon) = app.default_window_icon() {
            tray = tray.icon(icon.clone());
        }
        tray.build(app)?;
        Ok(())
    })();
    if let Err(e) = built {
        tracing::warn!(%e, "tray icon unavailable");
    }
}

/// Main window close → hide to the tray when `run_in_tray` is on.
pub fn on_window_event<R: Runtime>(core: &Arc<Core>, window: &Window<R>, event: &WindowEvent) {
    if let WindowEvent::CloseRequested { api, .. } = event {
        if window.label() == "main" && core.app_settings().run_in_tray {
            api.prevent_close();
            let _ = window.hide();
            tracing::info!("main window hidden to the tray");
        }
    }
}
