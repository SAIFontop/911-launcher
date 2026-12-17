//! In-game overlay (SYSTEM.md 2.6 "الشريط فوق اللعبة"): a second Tauri window that is transparent,
//! always on top, click-through (ignores the mouse), never takes focus and has no taskbar entry.
//!
//! **Limit:** it is an ordinary top-level window, so it shows over games in **Borderless** or
//! **Windowed** mode only; exclusive Fullscreen hides it (nothing is injected into the game). The UI
//! states this next to the toggle.

use l911_core::events::CoreEvent;
use tauri::{AppHandle, Manager, Runtime, WebviewUrl, WebviewWindowBuilder};

use crate::settings::PerfSettings;

pub const LABEL: &str = "overlay";
/// Page of the overlay (served by Vite in dev; built as an extra input in production, see
/// `docs/requests/perf.md`).
pub const PAGE: &str = "src/features/performance/overlay.html";
pub const WIDTH: f64 = 316.0;
pub const HEIGHT: f64 = 132.0;

fn create<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<tauri::WebviewWindow<R>> {
    let w = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App(PAGE.into()))
        .title("911 Overlay")
        .transparent(true)
        .decorations(false)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .focusable(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .inner_size(WIDTH, HEIGHT)
        .position(16.0, 16.0)
        .visible(true)
        .build()?;
    w.set_ignore_cursor_events(true)?;
    Ok(w)
}

/// Shows or hides the overlay; returns `true` when visible afterwards.
pub fn toggle<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<bool> {
    match app.get_webview_window(LABEL) {
        Some(w) if w.is_visible()? => {
            w.hide()?;
            Ok(false)
        }
        Some(w) => {
            w.show()?;
            w.set_always_on_top(true)?;
            w.set_ignore_cursor_events(true)?;
            Ok(true)
        }
        None => create(app).map(|_| true),
    }
}

pub fn set_visible<R: Runtime>(app: &AppHandle<R>, visible: bool) {
    let shown = app.get_webview_window(LABEL).and_then(|w| w.is_visible().ok()).unwrap_or(false);
    if shown != visible {
        if let Err(e) = toggle(app) {
            tracing::warn!(%e, "overlay");
        }
    }
}

/// Auto show/hide with the game when `overlay_auto` is on.
pub fn on_event<R: Runtime>(app: &AppHandle<R>, s: &PerfSettings, e: &CoreEvent) {
    if !s.overlay_auto {
        return;
    }
    let app = app.clone();
    match e {
        CoreEvent::GameStarted { .. } => {
            let a = app.clone();
            let _ = app.run_on_main_thread(move || set_visible(&a, true));
        }
        CoreEvent::GameExited { .. } => {
            let a = app.clone();
            let _ = app.run_on_main_thread(move || set_visible(&a, false));
        }
        _ => {}
    }
}
