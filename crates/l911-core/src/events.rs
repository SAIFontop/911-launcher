//! Event bus (SYSTEM.md 1.7).
//!
//! One `tokio::sync::broadcast` channel (capacity 1024) shared by every section. The app forwards
//! every event to the UI as the Tauri event [`UI_EVENT`] (`l911://event`) with the JSON shape
//! `{ "type": "<Variant>", "data": { ...fields } }`; `PreflightStep` is additionally emitted as
//! [`UI_PREFLIGHT_EVENT`] (`preflight://step`) with the bare step payload.
//!
//! Timestamps (`at`) are Unix milliseconds ([`crate::now_ms`]).
//! Adding a variant is a change to a shared part: sections ask the manager (docs/requests/).

use serde::{Deserialize, Serialize};
use specta::Type;
use tokio::sync::broadcast;

pub const UI_EVENT: &str = "l911://event";
pub const UI_PREFLIGHT_EVENT: &str = "preflight://step";
pub const BUS_CAPACITY: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum EndpointKind {
    Direct,
    Relay,
    CdnProxy,
    Private,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus {
    Running,
    Ok,
    Warning,
    Skipped,
    Failed,
    RolledBack,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    Confirmed,
    Likely,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ModChangeKind {
    Installed,
    Uninstalled,
    Enabled,
    Disabled,
    Updated,
    TemporarilyDisabled,
    Restored,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum FileChangeKind {
    Created,
    Modified,
    Removed,
    Renamed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum NotifyLevel {
    Info,
    Success,
    Warning,
    Error,
}

/// Payload of `PreflightStep` (also the payload of the `preflight://step` UI event).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PreflightStepEvent {
    /// Join attempt this step belongs to.
    pub session_id: String,
    /// Step id, e.g. `core.game_check`, `servers.status`.
    pub step: String,
    pub status: StepStatus,
    pub detail: Option<String>,
}

/// Every cross-section event (SYSTEM.md 1.7 table).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "type", content = "data")]
pub enum CoreEvent {
    GameStarted {
        pid: u32,
        build: Option<u32>,
        at: i64,
    },
    GameExited {
        pid: u32,
        exit_code: Option<i32>,
        duration_s: u64,
        at: i64,
    },
    ServerConnected {
        endpoint: String,
        endpoint_kind: EndpointKind,
        server_key: Option<String>,
        server_name: Option<String>,
        build: Option<u32>,
        pure_level: Option<u8>,
        at: i64,
    },
    ServerDisconnected {
        endpoint: String,
        reason: Option<String>,
        at: i64,
    },
    JoinRequested {
        target: String,
    },
    PreflightStep(PreflightStepEvent),
    CrashDetected {
        crash_id: String,
        signature: String,
        module: Option<String>,
        summary: String,
        confidence: Confidence,
        at: i64,
    },
    ModChanged {
        mod_id: String,
        kind: ModChangeKind,
        backup_id: Option<String>,
    },
    ProfileActivated {
        profile_id: String,
    },
    TweakChanged {
        tweak_id: String,
        applied: bool,
        fps_before: Option<f32>,
        fps_after: Option<f32>,
    },
    BackupCreated {
        backup_id: String,
        reason: String,
        files: u32,
    },
    GameFileChanged {
        path: String,
        kind: FileChangeKind,
        by_process: Option<String>,
    },
    RepairCompleted {
        fix_id: String,
        ok: bool,
        detail: Option<String>,
    },
    PerfSample {
        fps: f32,
        low1: f32,
        frametime_ms: f32,
        gpu_temp: Option<f32>,
        cpu_temp: Option<f32>,
        vram_mb: Option<u32>,
        /// Total VRAM of the GPU (NVML), so `vram_mb` can be read as a share.
        vram_total_mb: Option<u32>,
        ram_mb: Option<u32>,
        /// Latency to the connected server (servers section, TCP connect), `None` when not
        /// connected or not measured in the last minute.
        ping_ms: Option<u32>,
        at: i64,
    },
    FiveMUpdated {
        old_version: Option<String>,
        new_version: String,
    },
    Notify {
        level: NotifyLevel,
        title: String,
        message: String,
    },
}

impl CoreEvent {
    /// Variant name, as sent in the `type` field.
    pub fn kind(&self) -> &'static str {
        match self {
            CoreEvent::GameStarted { .. } => "GameStarted",
            CoreEvent::GameExited { .. } => "GameExited",
            CoreEvent::ServerConnected { .. } => "ServerConnected",
            CoreEvent::ServerDisconnected { .. } => "ServerDisconnected",
            CoreEvent::JoinRequested { .. } => "JoinRequested",
            CoreEvent::PreflightStep(_) => "PreflightStep",
            CoreEvent::CrashDetected { .. } => "CrashDetected",
            CoreEvent::ModChanged { .. } => "ModChanged",
            CoreEvent::ProfileActivated { .. } => "ProfileActivated",
            CoreEvent::TweakChanged { .. } => "TweakChanged",
            CoreEvent::BackupCreated { .. } => "BackupCreated",
            CoreEvent::GameFileChanged { .. } => "GameFileChanged",
            CoreEvent::RepairCompleted { .. } => "RepairCompleted",
            CoreEvent::PerfSample { .. } => "PerfSample",
            CoreEvent::FiveMUpdated { .. } => "FiveMUpdated",
            CoreEvent::Notify { .. } => "Notify",
        }
    }
}

/// Cheap to clone; every clone publishes into the same channel.
#[derive(Clone)]
pub struct EventBus {
    tx: broadcast::Sender<CoreEvent>,
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new()
    }
}

impl EventBus {
    pub fn new() -> Self {
        let (tx, _) = broadcast::channel(BUS_CAPACITY);
        EventBus { tx }
    }

    /// Publishes to every current subscriber. Never fails: with no subscriber the event is dropped.
    pub fn publish(&self, event: CoreEvent) {
        tracing::debug!(kind = event.kind(), "event");
        let _ = self.tx.send(event);
    }

    /// A receiver that sees every event published after this call.
    /// A slow receiver gets `RecvError::Lagged(n)` and must keep reading.
    pub fn subscribe(&self) -> broadcast::Receiver<CoreEvent> {
        self.tx.subscribe()
    }

    pub fn notify(&self, level: NotifyLevel, title: impl Into<String>, message: impl Into<String>) {
        self.publish(CoreEvent::Notify { level, title: title.into(), message: message.into() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_shape_is_type_and_data() {
        let e = CoreEvent::GameStarted { pid: 1, build: Some(3258), at: 5 };
        let v = serde_json::to_value(&e).unwrap();
        assert_eq!(v["type"], "GameStarted");
        assert_eq!(v["data"]["build"], 3258);
        let e = CoreEvent::PreflightStep(PreflightStepEvent {
            session_id: "s".into(),
            step: "core.launch".into(),
            status: StepStatus::RolledBack,
            detail: None,
        });
        let v = serde_json::to_value(&e).unwrap();
        assert_eq!(v["data"]["status"], "rolled_back");
    }

    #[tokio::test]
    async fn every_subscriber_receives() {
        let bus = EventBus::new();
        let mut a = bus.subscribe();
        let mut b = bus.subscribe();
        bus.publish(CoreEvent::ProfileActivated { profile_id: "p".into() });
        assert_eq!(a.recv().await.unwrap().kind(), "ProfileActivated");
        assert_eq!(b.recv().await.unwrap().kind(), "ProfileActivated");
    }
}
