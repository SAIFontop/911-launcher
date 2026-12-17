//! `SetNvidiaProfile` / `RestoreNvidiaProfile` (SYSTEM.md 1.11, 2.6 `nv.profile`).
//!
//! **Disabled in this build.** Driver profiles are changed through NvAPI's DRS interface, which is
//! reached via `nvapi_QueryInterface(<function id>)` with large versioned structs (`NVDRS_SETTING`
//! ≈ 12 KB of unions). Writing needs admin, and the only safe way to ship it is with an exact
//! save → write → revert cycle verified on the real driver. That cycle could not be run here
//! (no elevated session on the target machine during this wave), so instead of a half-verified
//! writer that could leave the user's driver profile changed, both commands refuse with the reason.
//! The perf section shows the same reason on the `nv.profile` tweak.

use l911_helper::{ErrorCode, NVIDIA_PROFILE_DISABLED_REASON};

pub fn disabled(cmd: &str) -> Result<serde_json::Value, (ErrorCode, String)> {
    Err((ErrorCode::NotImplemented, format!("{cmd}: {NVIDIA_PROFILE_DISABLED_REASON}")))
}
