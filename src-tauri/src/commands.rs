//! App-level commands for the shell UI (`invoke("core_…")`). Typed bindings: `ui/src/lib/ipc/core.gen.ts`.

use l911_core::backup::{BackupSummary, RestoreReport, VerifyReport};
use l911_core::game::GameStatus;
use l911_core::journal::JournalEntry;
use l911_core::preflight::PreflightReport;
use l911_core::{CoreState, CoreStatus, FiveMPaths, IpcResult};
use std::path::PathBuf;
use tauri::State;

/// Paths, game status, journal and registered preflight steps.
#[tauri::command]
pub fn core_status(core: State<'_, CoreState>) -> CoreStatus {
    core.status()
}

/// Re-runs FiveM discovery (after the user changed a path in settings).
#[tauri::command]
pub fn core_paths_rediscover(core: State<'_, CoreState>) -> IpcResult<FiveMPaths> {
    core.rediscover_paths()
}

#[tauri::command]
pub fn core_game_status(core: State<'_, CoreState>) -> GameStatus {
    core.game.status()
}

/// PLAY without a server. Progress streams as `preflight://step`.
#[tauri::command]
pub async fn core_launch(core: State<'_, CoreState>, allow_running: bool) -> IpcResult<PreflightReport> {
    core.inner().clone().launch(allow_running).await
}

/// PLAY a server: `target` = `host:port`, `[ipv6]:port` or `cfx.re/join/<code>`.
/// If the report's `error.code` is `core.game_running`, ask the user and call again with `allow_running = true`.
#[tauri::command]
pub async fn core_join(core: State<'_, CoreState>, target: String, allow_running: bool) -> IpcResult<PreflightReport> {
    core.inner().clone().join(&target, allow_running).await
}

/// Cancels the PLAY in progress (`None` = whichever runs) if it has not reached the launch step.
/// `true`: the run stops, rolls back, and its report ends with `core.preflight_cancelled`.
#[tauri::command]
pub fn core_preflight_cancel(core: State<'_, CoreState>, session_id: Option<String>) -> bool {
    core.preflight.cancel(session_id.as_deref())
}

/// Backups, newest first; with `path`, only those that contain it.
#[tauri::command]
pub fn core_backups_list(core: State<'_, CoreState>, path: Option<PathBuf>) -> IpcResult<Vec<BackupSummary>> {
    Ok(core.backups.list(path.as_deref())?)
}

/// Restores a backup (all of it, or only `only`). Refused while FiveM runs.
#[tauri::command]
pub async fn core_backup_restore(core: State<'_, CoreState>, id: String, only: Option<Vec<PathBuf>>) -> IpcResult<RestoreReport> {
    Ok(core.backups.restore_async(id, only).await?)
}

#[tauri::command]
pub async fn core_backup_verify(core: State<'_, CoreState>, id: String) -> IpcResult<VerifyReport> {
    Ok(core.backups.verify_async(id).await?)
}

/// Registered settings sections.
#[tauri::command]
pub fn core_settings_sections(core: State<'_, CoreState>) -> Vec<String> {
    core.settings.sections()
}

/// Current settings of a section (defaults if never saved).
#[tauri::command]
pub fn core_settings_get(core: State<'_, CoreState>, section: String) -> IpcResult<serde_json::Value> {
    Ok(core.settings.get_json(&section)?)
}

/// Validates and saves a section; returns the normalized value. Saving `app` re-runs path discovery.
#[tauri::command]
pub fn core_settings_set(core: State<'_, CoreState>, section: String, value: serde_json::Value) -> IpcResult<serde_json::Value> {
    let saved = core.settings.set_json(&section, value)?;
    if section == "app" {
        let _ = core.rediscover_paths();
    }
    Ok(saved)
}

/// Temporary changes still waiting to be undone.
#[tauri::command]
pub fn core_journal_pending(core: State<'_, CoreState>) -> Vec<JournalEntry> {
    core.journal.pending()
}
