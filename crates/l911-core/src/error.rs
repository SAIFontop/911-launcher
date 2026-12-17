//! Errors (SYSTEM.md 1.10).
//!
//! Every error that reaches the UI is an [`ErrorPayload`] `{ code, message_key, detail }`.
//! The UI shows the translation of `message_key`; `detail` is untranslated technical context.
//!
//! - `code`: stable, `<section>.<name>` (e.g. `core.game_running`, `servers.timeout`).
//! - `message_key`: `errors.<code>` by convention (see [`ErrorPayload::new`]).
//!
//! Sections keep their own `thiserror` enum and implement `From<TheirError> for ErrorPayload`,
//! then return `Result<T, ErrorPayload>` (alias [`IpcResult`]) from Tauri commands.

use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::Path;

pub type Result<T, E = CoreError> = std::result::Result<T, E>;
/// What every Tauri command returns.
pub type IpcResult<T> = std::result::Result<T, ErrorPayload>;

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("FiveM or the game is running; files cannot be changed now")]
    GameRunning,
    #[error("FiveM installation not found: {0}")]
    FiveMNotFound(String),
    #[error("invalid join target: {0}")]
    InvalidTarget(String),
    #[error("backup not found: {0}")]
    BackupNotFound(String),
    #[error("backup is damaged: {0}")]
    BackupCorrupt(String),
    #[error("content hash mismatch after writing {0}")]
    HashMismatch(String),
    #[error("I/O error at {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("settings error: {0}")]
    Settings(String),
    #[error("preflight step {step} failed: {detail}")]
    PreflightFailed { step: String, detail: String },
    #[error("a join is already in progress")]
    PreflightBusy,
    #[error("the join was cancelled")]
    PreflightCancelled,
    #[error("could not launch FiveM: {0}")]
    Launch(String),
    #[error("elevated helper: {0}")]
    Helper(String),
    #[error("elevation was refused or cancelled")]
    HelperDenied,
    #[error("not implemented yet: {0}")]
    NotImplemented(String),
    #[error("journal error: {0}")]
    Journal(String),
    #[error("{0}")]
    Other(String),
}

impl CoreError {
    pub fn io(path: impl AsRef<Path>) -> impl FnOnce(std::io::Error) -> CoreError {
        let path = path.as_ref().display().to_string();
        move |source| CoreError::Io { path, source }
    }

    /// Stable machine code, `core.<name>`.
    pub fn code(&self) -> &'static str {
        match self {
            CoreError::GameRunning => "core.game_running",
            CoreError::FiveMNotFound(_) => "core.fivem_not_found",
            CoreError::InvalidTarget(_) => "core.invalid_target",
            CoreError::BackupNotFound(_) => "core.backup_not_found",
            CoreError::BackupCorrupt(_) => "core.backup_corrupt",
            CoreError::HashMismatch(_) => "core.hash_mismatch",
            CoreError::Io { .. } => "core.io",
            CoreError::Json(_) => "core.json",
            CoreError::Settings(_) => "core.settings",
            CoreError::PreflightFailed { .. } => "core.preflight_failed",
            CoreError::PreflightBusy => "core.preflight_busy",
            CoreError::PreflightCancelled => "core.preflight_cancelled",
            CoreError::Launch(_) => "core.launch_failed",
            CoreError::Helper(_) => "core.helper",
            CoreError::HelperDenied => "core.helper_denied",
            CoreError::NotImplemented(_) => "core.not_implemented",
            CoreError::Journal(_) => "core.journal",
            CoreError::Other(_) => "core.other",
        }
    }
}

/// The error shape the UI receives.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ErrorPayload {
    pub code: String,
    pub message_key: String,
    pub detail: Option<String>,
}

impl ErrorPayload {
    /// `message_key` is derived as `errors.<code>`.
    pub fn new(code: impl Into<String>, detail: impl Into<Option<String>>) -> Self {
        let code = code.into();
        ErrorPayload { message_key: format!("errors.{code}"), code, detail: detail.into() }
    }
}

impl std::fmt::Display for ErrorPayload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.detail {
            Some(d) => write!(f, "{}: {}", self.code, d),
            None => write!(f, "{}", self.code),
        }
    }
}

impl std::error::Error for ErrorPayload {}

impl From<CoreError> for ErrorPayload {
    fn from(e: CoreError) -> Self {
        ErrorPayload::new(e.code(), Some(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_shape() {
        let p: ErrorPayload = CoreError::GameRunning.into();
        assert_eq!(p.code, "core.game_running");
        assert_eq!(p.message_key, "errors.core.game_running");
        let v = serde_json::to_value(&p).unwrap();
        assert!(v.get("code").is_some() && v.get("message_key").is_some() && v.get("detail").is_some());
    }
}
