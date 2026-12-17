//! Shared foundation: paths, game process, launch, preflight + journal, backups, events, settings,
//! errors, logging, elevated-helper client. Spec: docs/SYSTEM.md part 1.
//! Integration guide for section plugins: `crates/l911-core/README.md`.

pub mod backup;
pub mod core;
pub mod error;
pub mod events;
pub mod fivem_update;
pub mod fsutil;
pub mod game;
pub mod helper;
pub mod journal;
pub mod launch;
pub mod logging;
pub mod net;
pub mod paths;
pub mod preflight;
pub mod services;
pub mod settings;
pub mod tauri_glue;

pub use crate::core::{Core, CoreConfig, CoreStatus};
pub use backup::{Backup, BackupStore, GcPolicy};
pub use error::{CoreError, ErrorPayload, IpcResult, Result};
pub use events::{CoreEvent, EventBus};
pub use fsutil::now_ms;
pub use net::LivePing;
pub use paths::{AppDirs, FiveMPaths};
pub use preflight::{PreflightCtx, PreflightStep, StepOutcome};
pub use settings::{SectionSettings, SettingsStore};
pub use tauri_glue::{CoreExt, CoreState};

/// Re-exported so sections use the exact same versions as core.
pub use async_trait::async_trait;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
