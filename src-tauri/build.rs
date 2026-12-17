//! Build metadata for the About screen (`about::BuildInfo`). `scripts/package.ps1` sets
//! `L911_GIT_SHA` / `L911_BUILD_DATE`; a plain `cargo build` asks git and the clock.

use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn main() {
    println!("cargo:rerun-if-env-changed=L911_GIT_SHA");
    println!("cargo:rerun-if-env-changed=L911_BUILD_DATE");
    let sha = std::env::var("L911_GIT_SHA").ok().filter(|s| !s.is_empty()).or_else(git_sha).unwrap_or_else(|| "unknown".into());
    let date = std::env::var("L911_BUILD_DATE").ok().filter(|s| !s.is_empty()).unwrap_or_else(today_utc);
    println!("cargo:rustc-env=L911_GIT_SHA={sha}");
    println!("cargo:rustc-env=L911_BUILD_DATE={date}");
    println!("cargo:rustc-env=L911_TARGET={}", std::env::var("TARGET").unwrap_or_default());
    tauri_build::build()
}

fn git_sha() -> Option<String> {
    let out = Command::new("git").args(["rev-parse", "--short=10", "HEAD"]).output().ok()?;
    let sha = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (out.status.success() && !sha.is_empty()).then_some(sha)
}

/// `YYYY-MM-DD` (UTC) without a date crate: days since the epoch → civil date (H. Hinnant).
fn today_utc() -> String {
    let days = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() / 86_400).unwrap_or(0) as i64;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}
