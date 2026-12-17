//! Section errors (SYSTEM.md 1.10). Every variant has a stable code `files.<name>`.

use l911_core::{CoreError, ErrorPayload};

pub type Result<T, E = FilesError> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum FilesError {
    #[error(transparent)]
    Core(#[from] CoreError),
    #[error("{0} is outside the folders the launcher manages")]
    OutsideRoots(String),
    #[error("{0} is read-only (GTA V install or FiveM cache)")]
    ReadOnly(String),
    #[error("{0} does not exist")]
    NotFound(String),
    #[error("{path} is {size} bytes; the editor opens text files up to {limit} bytes")]
    TooLarge { path: String, size: u64, limit: u64 },
    #[error("{0} is a binary file")]
    Binary(String),
    #[error("the content has {0} error(s); fix them or save anyway")]
    Invalid(u32),
    #[error("the content cannot be stored as {0}")]
    Encoding(String),
    #[error("{0} changed on disk since it was opened; reload it first")]
    Conflict(String),
    #[error("no baseline yet")]
    NoBaseline,
    #[error("{0} is not in this backup")]
    NotInBackup(String),
    #[error("unknown visual editor: {0}")]
    UnknownVisual(String),
    #[error("{0}")]
    Visual(String),
    #[error("schema {0} is damaged: {1}")]
    Schema(String, String),
    #[error("gtaformats sidecar not found ({0})")]
    SidecarMissing(String),
    #[error("gtaformats sidecar speaks protocol {got}, expected {expected}")]
    SidecarProtocol { got: u32, expected: u32 },
    #[error("gtaformats sidecar exited: {0}")]
    SidecarExited(String),
    #[error("gtaformats sidecar did not answer within {0} s")]
    SidecarTimeout(u64),
    /// Error returned by the sidecar itself (`code` from PROTOCOL.md §4).
    #[error("{code}: {message}")]
    Sidecar { code: String, message: String },
    #[error("I/O error at {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
}

impl FilesError {
    pub fn io(path: impl AsRef<std::path::Path>) -> impl FnOnce(std::io::Error) -> FilesError {
        let path = path.as_ref().display().to_string();
        move |source| FilesError::Io { path, source }
    }

    pub fn code(&self) -> String {
        let c = match self {
            FilesError::Core(e) => return e.code().to_string(),
            FilesError::OutsideRoots(_) => "files.outside_roots",
            FilesError::ReadOnly(_) => "files.read_only",
            FilesError::NotFound(_) => "files.not_found",
            FilesError::TooLarge { .. } => "files.too_large",
            FilesError::Binary(_) => "files.binary",
            FilesError::Invalid(_) => "files.invalid",
            FilesError::Encoding(_) => "files.encoding",
            FilesError::Conflict(_) => "files.conflict",
            FilesError::NoBaseline => "files.no_baseline",
            FilesError::NotInBackup(_) => "files.not_in_backup",
            FilesError::UnknownVisual(_) => "files.unknown_visual",
            FilesError::Visual(_) => "files.visual",
            FilesError::Schema(..) => "files.schema",
            FilesError::SidecarMissing(_) => "files.sidecar_missing",
            FilesError::SidecarProtocol { .. } => "files.sidecar_protocol",
            FilesError::SidecarExited(_) => "files.sidecar_exited",
            FilesError::SidecarTimeout(_) => "files.sidecar_timeout",
            FilesError::Sidecar { code, .. } => return format!("files.sidecar.{code}"),
            FilesError::Io { .. } => "files.io",
        };
        c.to_string()
    }
}

impl From<FilesError> for ErrorPayload {
    fn from(e: FilesError) -> Self {
        match e {
            FilesError::Core(c) => c.into(),
            other => ErrorPayload::new(other.code(), Some(other.to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_namespaced() {
        let p: ErrorPayload = FilesError::Invalid(2).into();
        assert_eq!(p.code, "files.invalid");
        assert_eq!(p.message_key, "errors.files.invalid");
        let p: ErrorPayload = FilesError::Sidecar { code: "rpf.bad_header".into(), message: "x".into() }.into();
        assert_eq!(p.code, "files.sidecar.rpf.bad_header");
        let p: ErrorPayload = FilesError::Core(CoreError::GameRunning).into();
        assert_eq!(p.code, "core.game_running");
    }
}
