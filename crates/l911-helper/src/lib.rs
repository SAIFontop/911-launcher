//! Wire protocol of the elevated helper (docs/SYSTEM.md 1.11).
//!
//! Transport: a Windows named pipe, one JSON object per line (UTF-8, `\n` terminated),
//! request/response strictly alternating. The helper accepts **only** the fixed
//! [`Request`] variants below; there is no free-form command.
//!
//! The client lives in `l911_core::helper::HelperClient`; the server is this crate's binary.

use serde::{Deserialize, Serialize};

/// Every pipe name starts with this prefix, followed by a random token chosen by the client.
pub const PIPE_PREFIX: &str = r"\\.\pipe\l911-helper-";
/// Longest accepted request/response line, in bytes.
pub const MAX_LINE: usize = 64 * 1024;
/// The helper exits after this long without a request.
pub const IDLE_TIMEOUT_SECS: u64 = 10 * 60;
/// Protocol version, answered by `Ping`.
pub const PROTOCOL_VERSION: u32 = 1;

/// Process priority levels the helper may set. `Realtime` is deliberately absent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PriorityLevel {
    Normal,
    AboveNormal,
    High,
}

/// NVIDIA driver profile values (perf session fills in the implementation; see SYSTEM.md 2.6).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NvidiaProfileSettings {
    pub low_latency: Option<String>,
    pub power_management: Option<String>,
    pub shader_cache_mb: Option<u32>,
}

/// The fixed command list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Request {
    Ping,
    /// Activates a power scheme; answers `{ "previous": "<guid>" }`.
    SetPowerPlan { guid: String },
    /// Re-activates `guid`, or the scheme that was active before the last `SetPowerPlan`.
    RestorePowerPlan { guid: Option<String> },
    PurgeStandbyList,
    /// Only FiveM / GTA processes are accepted as targets.
    SetProcessPriority { pid: u32, level: PriorityLevel },
    StartPresentmon { process_name: String },
    StopPresentmon,
    SetNvidiaProfile { settings: NvidiaProfileSettings },
    RestoreNvidiaProfile,
    /// Asks the helper to exit now.
    Shutdown,
}

impl Request {
    pub fn name(&self) -> &'static str {
        match self {
            Request::Ping => "ping",
            Request::SetPowerPlan { .. } => "set_power_plan",
            Request::RestorePowerPlan { .. } => "restore_power_plan",
            Request::PurgeStandbyList => "purge_standby_list",
            Request::SetProcessPriority { .. } => "set_process_priority",
            Request::StartPresentmon { .. } => "start_presentmon",
            Request::StopPresentmon => "stop_presentmon",
            Request::SetNvidiaProfile { .. } => "set_nvidia_profile",
            Request::RestoreNvidiaProfile => "restore_nvidia_profile",
            Request::Shutdown => "shutdown",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Envelope {
    pub id: u64,
    #[serde(flatten)]
    pub request: Request,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// Malformed line or unknown command.
    BadRequest,
    InvalidArgument,
    /// The target is not allowed (e.g. priority on a non-game process).
    Denied,
    /// The OS call failed.
    Failed,
    /// Typed stub: the command exists in the protocol but is not built yet.
    NotImplemented,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Response {
    Ok {
        id: u64,
        #[serde(default)]
        data: serde_json::Value,
    },
    Error {
        id: u64,
        code: ErrorCode,
        message: String,
    },
}

impl Response {
    pub fn id(&self) -> u64 {
        match self {
            Response::Ok { id, .. } | Response::Error { id, .. } => *id,
        }
    }
}

/// `true` when `name` is a pipe name the helper will serve: prefix + 16..64 chars of `[A-Za-z0-9-]`.
pub fn valid_pipe_name(name: &str) -> bool {
    let Some(token) = name.strip_prefix(PIPE_PREFIX) else {
        return false;
    };
    (16..=64).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Parses `{xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx}` (braces optional) into canonical lowercase form.
pub fn normalize_guid(s: &str) -> Option<String> {
    let t = s.trim().trim_start_matches('{').trim_end_matches('}');
    let groups: Vec<&str> = t.split('-').collect();
    let lens = [8, 4, 4, 4, 12];
    if groups.len() != 5 {
        return None;
    }
    for (g, l) in groups.iter().zip(lens) {
        if g.len() != l || !g.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
    }
    Some(t.to_ascii_lowercase())
}

/// Image names the helper will change the priority of (case-insensitive prefix match on the file name).
pub fn priority_target_allowed(image_file_name: &str) -> bool {
    let n = image_file_name.to_ascii_lowercase();
    n.starts_with("fivem") || n.starts_with("gta5")
}

/// PresentMon build the helper runs (Intel, MIT; see `sidecars/presentmon/README.md`).
pub const PRESENTMON_VERSION: &str = "2.6.1";
/// File name of the pinned PresentMon binary, looked up in `presentmon\` beside the helper.
pub const PRESENTMON_EXE: &str = "PresentMon-2.6.1-x64.exe";
/// SHA-256 of [`PRESENTMON_EXE`] (GitHub release asset digest). The elevated helper refuses any other file.
pub const PRESENTMON_SHA256: &str = "809c339627136cb618b1c702a330045614d90bed42a9a4c74f0d817d8142845a";
/// ETW session name used by the helper's PresentMon (stopped on `StopPresentmon` and on helper exit).
pub const PRESENTMON_SESSION: &str = "L911PresentMon";

/// Named pipe the launcher listens on for PresentMon CSV lines. Created by the launcher (the helper's
/// parent) before `StartPresentmon`; the helper connects as a client and checks that the server PID is
/// its parent, so CSV only ever goes to the launcher that started it.
pub fn presentmon_data_pipe(parent_pid: u32) -> String {
    format!(r"\\.\pipe\l911-presentmon-{parent_pid}")
}

/// Process names PresentMon may be pointed at: FiveM's game process and plain GTA V.
/// `FiveM_GTAProcess.exe`, `FiveM_b3258_GTAProcess.exe`, `FiveM_cl2_b3889_GTAProcess.exe`, `GTA5.exe`.
pub fn presentmon_target_allowed(process_name: &str) -> bool {
    let n = process_name.to_ascii_lowercase();
    if n == "gta5.exe" {
        return true;
    }
    let Some(rest) = n.strip_prefix("fivem_").and_then(|r| r.strip_suffix("gtaprocess.exe")) else {
        return false;
    };
    let rest = rest.strip_prefix("cl2_").unwrap_or(rest);
    if rest.is_empty() {
        return true;
    }
    match rest.strip_prefix('b').and_then(|r| r.strip_suffix('_')) {
        Some(digits) => !digits.is_empty() && digits.len() <= 6 && digits.bytes().all(|b| b.is_ascii_digit()),
        None => false,
    }
}

/// Why `SetNvidiaProfile` / `RestoreNvidiaProfile` are disabled in this build (shown by the UI).
pub const NVIDIA_PROFILE_DISABLED_REASON: &str = "NVIDIA profile tweak is disabled in this build: \
NvAPI driver-settings (DRS) writes go through undocumented function IDs and large versioned structs, \
and writing + reverting a real driver profile could not be verified end-to-end (elevated) on the \
target machine. It stays off rather than risk leaving the driver profile changed.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_wire_format() {
        let e = Envelope { id: 7, request: Request::SetProcessPriority { pid: 42, level: PriorityLevel::High } };
        let s = serde_json::to_string(&e).unwrap();
        assert_eq!(s, r#"{"id":7,"cmd":"set_process_priority","pid":42,"level":"high"}"#);
        let back: Envelope = serde_json::from_str(&s).unwrap();
        assert_eq!(back, e);
    }

    #[test]
    fn unknown_command_rejected() {
        assert!(serde_json::from_str::<Envelope>(r#"{"id":1,"cmd":"run_shell","line":"calc"}"#).is_err());
    }

    #[test]
    fn pipe_names() {
        assert!(valid_pipe_name(r"\\.\pipe\l911-helper-0123456789abcdef"));
        assert!(!valid_pipe_name(r"\\.\pipe\l911-helper-short"));
        assert!(!valid_pipe_name(r"\\.\pipe\other-0123456789abcdef"));
        assert!(!valid_pipe_name(r"\\.\pipe\l911-helper-0123456789abcdef\..\x"));
    }

    #[test]
    fn guids() {
        assert_eq!(
            normalize_guid("{8C5E7FDA-E8BF-4A96-9A85-A6E23A8C635C}").as_deref(),
            Some("8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c")
        );
        assert!(normalize_guid("8c5e7fda-e8bf-4a96-9a85").is_none());
        assert!(normalize_guid("zzzzzzzz-e8bf-4a96-9a85-a6e23a8c635c").is_none());
    }

    #[test]
    fn presentmon_targets() {
        for ok in ["FiveM_GTAProcess.exe", "FiveM_b3258_GTAProcess.exe", "fivem_cl2_b3889_gtaprocess.exe", "FiveM_cl2_GTAProcess.exe", "GTA5.exe"] {
            assert!(presentmon_target_allowed(ok), "{ok}");
        }
        for bad in ["explorer.exe", "FiveM.exe", "FiveM_b_GTAProcess.exe", "FiveM_bx1_GTAProcess.exe", "FiveM_b3258_GTAProcess.exe --etl_file x", "FiveM_b3258GTAProcess.exe", "FiveM_b1234567_GTAProcess.exe", ""] {
            assert!(!presentmon_target_allowed(bad), "{bad}");
        }
        assert_eq!(presentmon_data_pipe(42), r"\\.\pipe\l911-presentmon-42");
        assert_eq!(PRESENTMON_SHA256.len(), 64);
    }

    #[test]
    fn priority_targets() {
        assert!(priority_target_allowed("FiveM_b3258_GTAProcess.exe"));
        assert!(priority_target_allowed("GTA5.exe"));
        assert!(!priority_target_allowed("explorer.exe"));
    }
}
