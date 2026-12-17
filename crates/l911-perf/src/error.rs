use l911_core::{CoreError, ErrorPayload};

/// Errors of the performance section. Codes are `perf.<kind>`; the UI shows `errors.perf.<kind>`.
#[derive(Debug, thiserror::Error)]
pub enum PerfError {
    #[error("unknown tweak {0}")]
    UnknownTweak(String),
    #[error("{0}")]
    Unavailable(String),
    #[error("the game must be running for this")]
    GameNotRunning,
    #[error("no frame data (PresentMon is not capturing the game)")]
    NoFrames,
    #[error("a benchmark is already running")]
    BenchmarkRunning,
    #[error("benchmark {0} not found")]
    BenchmarkNotFound(i64),
    #[error("auto-tune: {0}")]
    AutoTune(String),
    #[error("settings file: {0}")]
    SettingsFile(String),
    #[error("database: {0}")]
    Db(String),
    #[error("{0}")]
    System(String),
    #[error(transparent)]
    Core(#[from] CoreError),
}

impl PerfError {
    pub fn code(&self) -> String {
        match self {
            PerfError::UnknownTweak(_) => "perf.unknown_tweak".into(),
            PerfError::Unavailable(_) => "perf.unavailable".into(),
            PerfError::GameNotRunning => "perf.game_not_running".into(),
            PerfError::NoFrames => "perf.no_frames".into(),
            PerfError::BenchmarkRunning => "perf.benchmark_running".into(),
            PerfError::BenchmarkNotFound(_) => "perf.benchmark_not_found".into(),
            PerfError::AutoTune(_) => "perf.autotune".into(),
            PerfError::SettingsFile(_) => "perf.settings_file".into(),
            PerfError::Db(_) => "perf.db".into(),
            PerfError::System(_) => "perf.system".into(),
            PerfError::Core(e) => e.code().to_string(),
        }
    }
}

impl From<PerfError> for ErrorPayload {
    fn from(e: PerfError) -> Self {
        ErrorPayload::new(e.code(), Some(e.to_string()))
    }
}

impl From<rusqlite::Error> for PerfError {
    fn from(e: rusqlite::Error) -> Self {
        PerfError::Db(e.to_string())
    }
}

impl From<ErrorPayload> for PerfError {
    fn from(e: ErrorPayload) -> Self {
        PerfError::System(format!("{}: {}", e.code, e.detail.unwrap_or_default()))
    }
}

pub type PerfResult<T> = Result<T, PerfError>;
