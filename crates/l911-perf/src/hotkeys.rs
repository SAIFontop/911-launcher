//! Global hotkeys (work while the game has focus): toggle the overlay, start a benchmark.
//! Registered with `global-hotkey` on the main thread (its message window lives there).

use std::cell::RefCell;
use std::sync::Arc;

use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use tauri::{AppHandle, Runtime};

use crate::service::PerfService;

thread_local! {
    static MANAGER: RefCell<Option<GlobalHotKeyManager>> = const { RefCell::new(None) };
}

/// Parses `Ctrl+Shift+F10`-style strings.
pub fn parse(s: &str) -> Option<HotKey> {
    s.trim().parse::<HotKey>().ok()
}

pub fn install<R: Runtime>(app: AppHandle<R>, svc: Arc<PerfService>) {
    let s = svc.settings();
    let (overlay, bench) = (parse(&s.hotkey_overlay), parse(&s.hotkey_benchmark));
    let app2 = app.clone();
    let r = app.run_on_main_thread(move || {
        let manager = match GlobalHotKeyManager::new() {
            Ok(m) => m,
            Err(e) => {
                tracing::warn!(%e, "global hotkeys unavailable");
                return;
            }
        };
        for hk in [overlay, bench].into_iter().flatten() {
            if let Err(e) = manager.register(hk) {
                tracing::warn!(%e, ?hk, "hotkey taken by another program");
            }
        }
        MANAGER.with(|m| *m.borrow_mut() = Some(manager));
        let (ov_id, bench_id) = (overlay.map(|h| h.id()), bench.map(|h| h.id()));
        GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
            if e.state != HotKeyState::Pressed {
                return;
            }
            if Some(e.id) == ov_id {
                let a = app2.clone();
                let _ = app2.run_on_main_thread(move || {
                    if let Err(e) = crate::overlay::toggle(&a) {
                        tracing::warn!(%e, "overlay toggle");
                    }
                });
            } else if Some(e.id) == bench_id {
                let svc = svc.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = svc.benchmark_start("hotkey") {
                        tracing::info!(%e, "benchmark hotkey");
                    }
                });
            }
        }));
    });
    if let Err(e) = r {
        tracing::warn!(%e, "hotkeys not installed");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn default_hotkeys_parse() {
        let s = crate::settings::PerfSettings::default();
        assert!(super::parse(&s.hotkey_overlay).is_some());
        assert!(super::parse(&s.hotkey_benchmark).is_some());
        assert!(super::parse("Nope+Q").is_none());
    }
}
