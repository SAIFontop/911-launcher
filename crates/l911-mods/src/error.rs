//! Errors of the mods section. Every variant maps to a stable `mods.*` code (UI: `errors.mods.*`).

use l911_core::ErrorPayload;

#[derive(Debug, thiserror::Error)]
pub enum ModsError {
    #[error("{0}")]
    Core(#[from] l911_core::CoreError),
    #[error("{0}")]
    Payload(ErrorPayload),
    #[error("database: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("{path}: {source}")]
    Io { path: String, source: std::io::Error },
    #[error("archive: {0}")]
    Archive(String),
    #[error("unsupported archive format: {0}")]
    ArchiveUnsupported(String),
    #[error("rejected: {0}")]
    Rejected(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("{0}")]
    Invalid(String),
    #[error("locked: {0}")]
    Locked(String),
    #[error("needs consent: {0}")]
    NeedsConsent(String),
    #[error("sidecar: {code}: {message}")]
    Sidecar { code: String, message: String },
    #[error("xml: {0}")]
    Xml(String),
    #[error("verification failed: {0}")]
    Verify(String),
    #[error("install failed and was rolled back: {0}")]
    RolledBack(String),
    #[error("injected failure: {0}")]
    Injected(String),
}

pub type Result<T> = std::result::Result<T, ModsError>;

impl ModsError {
    pub fn io(path: impl AsRef<std::path::Path>) -> impl FnOnce(std::io::Error) -> ModsError {
        let p = path.as_ref().display().to_string();
        move |source| ModsError::Io { path: p, source }
    }

    pub fn code(&self) -> String {
        match self {
            ModsError::Core(e) => e.code().to_string(),
            ModsError::Payload(p) => p.code.clone(),
            ModsError::Db(_) => "mods.db".into(),
            ModsError::Io { .. } => "mods.io".into(),
            ModsError::Archive(_) => "mods.archive".into(),
            ModsError::ArchiveUnsupported(_) => "mods.archive_unsupported".into(),
            ModsError::Rejected(_) => "mods.rejected".into(),
            ModsError::NotFound(_) => "mods.not_found".into(),
            ModsError::Invalid(_) => "mods.invalid".into(),
            ModsError::Locked(_) => "mods.locked".into(),
            ModsError::NeedsConsent(_) => "mods.needs_consent".into(),
            ModsError::Sidecar { code, .. } => format!("mods.sidecar.{code}"),
            ModsError::Xml(_) => "mods.xml".into(),
            ModsError::Verify(_) => "mods.verify_failed".into(),
            ModsError::RolledBack(_) => "mods.rolled_back".into(),
            ModsError::Injected(_) => "mods.injected".into(),
        }
    }
}

impl From<ErrorPayload> for ModsError {
    fn from(p: ErrorPayload) -> Self {
        ModsError::Payload(p)
    }
}

impl From<l911_files::error::FilesError> for ModsError {
    fn from(e: l911_files::error::FilesError) -> Self {
        match e {
            l911_files::error::FilesError::Sidecar { code, message } => ModsError::Sidecar { code, message },
            other => ModsError::Payload(other.into()),
        }
    }
}

impl From<serde_json::Error> for ModsError {
    fn from(e: serde_json::Error) -> Self {
        ModsError::Invalid(e.to_string())
    }
}

impl From<zip::result::ZipError> for ModsError {
    fn from(e: zip::result::ZipError) -> Self {
        ModsError::Archive(e.to_string())
    }
}

impl From<ModsError> for ErrorPayload {
    fn from(e: ModsError) -> Self {
        match e {
            ModsError::Core(c) => c.into(),
            ModsError::Payload(p) => p,
            other => ErrorPayload::new(other.code(), Some(other.to_string())),
        }
    }
}
