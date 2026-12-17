//! Logging (SYSTEM.md 1.10): `tracing` → one file per day in `logs/` (`911launcher.<date>.log`),
//! 14 files kept. Debug builds also print to stderr. Level from `L911_LOG` (`info` by default).

use crate::error::{CoreError, Result};
use std::path::Path;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{Builder, Rotation};
use tracing_subscriber::{fmt, prelude::*, EnvFilter};

pub const LOG_RETENTION_DAYS: usize = 14;

/// Keep this alive for the whole program; dropping it flushes the log.
pub struct LogGuard(#[allow(dead_code)] WorkerGuard);

/// Installs the global subscriber. Returns `Ok(None)` if one is already installed (tests).
pub fn init_logging(dir: &Path) -> Result<Option<LogGuard>> {
    std::fs::create_dir_all(dir).map_err(CoreError::io(dir))?;
    let appender = Builder::new()
        .rotation(Rotation::DAILY)
        .filename_prefix("911launcher")
        .filename_suffix("log")
        .max_log_files(LOG_RETENTION_DAYS)
        .build(dir)
        .map_err(|e| CoreError::Other(format!("log appender: {e}")))?;
    let (writer, guard) = tracing_appender::non_blocking(appender);
    let filter = EnvFilter::try_from_env("L911_LOG").unwrap_or_else(|_| EnvFilter::new("info,minidump=error,minidump_processor=error,minidump_unwind=error"));
    let file_layer = fmt::layer().with_writer(writer).with_ansi(false).with_target(true);
    let stderr_layer = cfg!(debug_assertions).then(|| fmt::layer().with_writer(std::io::stderr));
    let installed = tracing_subscriber::registry().with(filter).with(file_layer).with(stderr_layer).try_init().is_ok();
    if installed {
        install_panic_hook();
        Ok(Some(LogGuard(guard)))
    } else {
        Ok(None)
    }
}

/// Panics are logged before the default hook runs (background-service panics are also caught by
/// the supervisor, see `services`).
fn install_panic_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!(panic = %info, "panic");
        default(info);
    }));
}

#[cfg(test)]
mod tests {
    #[test]
    fn writes_a_daily_file() {
        let d = tempfile::tempdir().unwrap();
        let g = super::init_logging(d.path()).unwrap();
        if g.is_some() {
            tracing::info!("hello log");
            drop(g);
            let files: Vec<_> = std::fs::read_dir(d.path()).unwrap().flatten().collect();
            assert_eq!(files.len(), 1);
            let name = files[0].file_name().to_string_lossy().into_owned();
            assert!(name.starts_with("911launcher.") && name.ends_with(".log"), "{name}");
            assert!(std::fs::read_to_string(files[0].path()).unwrap().contains("hello log"));
        }
    }
}
