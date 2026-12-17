//! Self-update (SYSTEM.md 1.12) through `tauri-plugin-updater`, signed with the minisign key whose
//! public half is in `tauri.conf.json` (`plugins.updater.pubkey`). The private key never enters the
//! repo (`%USERPROFILE%\.l911\updater.key`, read by `scripts/package.ps1`).
//!
//! The endpoint is a placeholder (`*.invalid`, guaranteed not to resolve) until a release server
//! exists, so every check reports `unreachable` cleanly. Checks: once shortly after start, then every
//! 6 hours, and on demand from the About screen. Installing is refused while FiveM runs.

use l911_core::{CoreState, ErrorPayload, IpcResult};
use serde::Serialize;
use specta::Type;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, Runtime, State};
use tauri_plugin_updater::UpdaterExt;

/// Emitted with an [`UpdateStatus`] when a background check finds a newer version.
pub const UI_UPDATE_EVENT: &str = "l911://update-available";
pub const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const FIRST_CHECK_AFTER: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum UpdateState {
    UpToDate,
    Available,
    /// The update server could not be reached (offline, DNS, placeholder endpoint, no manifest).
    Unreachable,
    /// Reached, but the answer was unusable (bad signature, bad manifest, …).
    Error,
    /// The updater plugin is not registered (tests, dev tools).
    Disabled,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct UpdateStatus {
    pub state: UpdateState,
    pub current: String,
    pub version: Option<String>,
    /// Release date as given by the manifest (RFC 3339).
    pub date: Option<String>,
    pub notes: Option<String>,
    pub detail: Option<String>,
    /// Unix ms of this check.
    pub checked_at: u64,
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn status(state: UpdateState, detail: Option<String>) -> UpdateStatus {
    UpdateStatus { state, current: l911_core::VERSION.to_string(), version: None, date: None, notes: None, detail, checked_at: now_ms() }
}

/// Network-type failures are "unreachable"; anything else (signature, manifest shape) is an error.
pub fn classify(e: &tauri_plugin_updater::Error) -> UpdateState {
    use tauri_plugin_updater::Error as E;
    match e {
        E::Reqwest(_) | E::ReleaseNotFound | E::Network(_) | E::EmptyEndpoints => UpdateState::Unreachable,
        _ => UpdateState::Error,
    }
}

/// Managed by `run()` next to the plugin: `app.updater()` panics when the plugin is not registered.
pub struct UpdaterEnabled;

fn enabled<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.try_state::<UpdaterEnabled>().is_some()
}

pub async fn check<R: Runtime>(app: &AppHandle<R>) -> UpdateStatus {
    if !enabled(app) {
        return status(UpdateState::Disabled, None);
    }
    let updater = match app.updater() {
        Ok(u) => u,
        Err(e) => return status(UpdateState::Disabled, Some(e.to_string())),
    };
    match updater.check().await {
        Ok(None) => status(UpdateState::UpToDate, None),
        Ok(Some(u)) => UpdateStatus {
            state: UpdateState::Available,
            current: u.current_version.clone(),
            version: Some(u.version.clone()),
            date: u.raw_json.get("pub_date").and_then(|d| d.as_str()).map(str::to_string),
            notes: u.body.clone(),
            detail: None,
            checked_at: now_ms(),
        },
        Err(e) => status(classify(&e), Some(e.to_string())),
    }
}

/// Checks the update server now. Never fails: the state says what happened.
#[tauri::command]
pub async fn app_update_check<R: Runtime>(app: AppHandle<R>) -> UpdateStatus {
    check(&app).await
}

/// Downloads, verifies (minisign) and runs the new installer; the app then exits for it.
/// Refused while FiveM or the game runs (`core.game_running`).
#[tauri::command]
pub async fn app_update_install<R: Runtime>(app: AppHandle<R>, core: State<'_, CoreState>) -> IpcResult<()> {
    if core.is_running() {
        return Err(ErrorPayload::new("core.game_running", None));
    }
    if !enabled(&app) {
        return Err(ErrorPayload::new("app.update_failed", Some("updater disabled".into())));
    }
    let updater = app.updater().map_err(|e| ErrorPayload::new("app.update_failed", Some(e.to_string())))?;
    let update = updater
        .check()
        .await
        .map_err(|e| ErrorPayload::new("app.update_failed", Some(e.to_string())))?
        .ok_or_else(|| ErrorPayload::new("app.update_none", None))?;
    let bytes = update.download(|_, _| {}, || {}).await.map_err(|e| ErrorPayload::new("app.update_failed", Some(e.to_string())))?;
    // Last look before handing over to the installer: the game may have started during the download.
    if core.is_running() {
        return Err(ErrorPayload::new("core.game_running", None));
    }
    let core = core.inner().clone();
    let _ = tokio::time::timeout(Duration::from_secs(3), core.shutdown()).await;
    update.install(bytes).map_err(|e| ErrorPayload::new("app.update_failed", Some(e.to_string())))?;
    app.restart();
}

/// Background checks (start + every [`CHECK_EVERY`]); only "available" reaches the UI.
pub fn spawn_background_checks<R: Runtime>(app: AppHandle<R>) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK_AFTER).await;
        loop {
            let s = check(&app).await;
            match s.state {
                UpdateState::Available => {
                    tracing::info!(version = ?s.version, "update available");
                    let _ = app.emit(UI_UPDATE_EVENT, &s);
                }
                UpdateState::Disabled => return,
                _ => tracing::debug!(state = ?s.state, detail = ?s.detail, "update check"),
            }
            tokio::time::sleep(CHECK_EVERY).await;
        }
    });
}
