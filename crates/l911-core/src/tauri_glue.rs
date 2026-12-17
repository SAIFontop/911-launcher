//! Tauri integration: reaching [`Core`] from any plugin, and forwarding events to the UI.

use crate::core::Core;
use crate::events::{CoreEvent, UI_EVENT, UI_PREFLIGHT_EVENT};
use std::sync::Arc;
use tauri::{Emitter, Manager, Runtime};
use tokio::sync::broadcast::error::RecvError;

/// The managed state type. The app does `builder.manage(core)` with an `Arc<Core>`.
pub type CoreState = Arc<Core>;

/// `app.core()` from anything that is a Tauri `Manager` (App, AppHandle, Window, plugin setup's `app`).
pub trait CoreExt<R: Runtime> {
    /// The shared core. Panics if the app did not manage it (programming error).
    fn core(&self) -> Arc<Core>;
    /// Same, without panicking.
    fn try_core(&self) -> Option<Arc<Core>>;
}

impl<R: Runtime, M: Manager<R>> CoreExt<R> for M {
    fn core(&self) -> Arc<Core> {
        self.try_core().expect("l911-core state is not managed: Core must be managed before plugins are registered")
    }

    fn try_core(&self) -> Option<Arc<Core>> {
        self.try_state::<CoreState>().map(|s| s.inner().clone())
    }
}

/// Forwards every bus event to all webviews as `l911://event` (and `PreflightStep` also as
/// `preflight://step`). Runs until the bus is dropped.
pub fn spawn_event_forwarder<R: Runtime>(app: tauri::AppHandle<R>, core: &Core) {
    let mut rx = core.events.subscribe();
    tauri::async_runtime::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    if let CoreEvent::PreflightStep(step) = &ev {
                        let _ = app.emit(UI_PREFLIGHT_EVENT, step);
                    }
                    if let Err(e) = app.emit(UI_EVENT, &ev) {
                        tracing::warn!(%e, "event forward failed");
                    }
                }
                Err(RecvError::Lagged(n)) => tracing::warn!(missed = n, "UI event forwarder lagged"),
                Err(RecvError::Closed) => return,
            }
        }
    });
}
