//! CitizenFX log tail: the last lines written before the crash.
//!
//! Files are `logs\CitizenFX_log_<YYYY-MM-DD>T<HHMMSS>.log`, one per launch; the name and the
//! `--- BEGIN LOGGING AT … ---` line are UTC. Each line starts with `[ <ms> ]`, milliseconds since
//! the launcher started (docs/findings/crash.md).

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;

pub const TAIL_LINES: usize = 200;
/// The dump is written a moment after the fault; keep lines up to this much later.
const SLACK_MS: i64 = 5_000;

static NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^CitizenFX_log_(\d{4})-(\d{2})-(\d{2})T(\d{2})(\d{2})(\d{2})\.log$").unwrap());
static BEGIN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\[\s*(\d+)\]\s.*--- BEGIN LOGGING AT \w{3} (\w{3}) +(\d{1,2}) (\d{2}):(\d{2}):(\d{2}) (\d{4}) ---").unwrap()
});
static STAMP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\[\s*(\d+)\]").unwrap());
static USER_DIR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)([A-Z]:[\\/]+Users[\\/]+)[^\\/\s]+").unwrap());

/// Days since 1970-01-01 for a civil date (Howard Hinnant's algorithm).
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn utc_ms(y: i64, mo: i64, d: i64, h: i64, mi: i64, s: i64) -> i64 {
    ((days_from_civil(y, mo, d) * 24 + h) * 60 + mi) * 60_000 + s * 1000
}

fn month(name: &str) -> Option<i64> {
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]
        .iter()
        .position(|m| *m == name)
        .map(|i| i as i64 + 1)
}

/// Start time (UTC ms) encoded in a log file name.
pub fn log_start_from_name(name: &str) -> Option<i64> {
    let c = NAME.captures(name)?;
    let n = |i: usize| c[i].parse::<i64>().ok();
    Some(utc_ms(n(1)?, n(2)?, n(3)?, n(4)?, n(5)?, n(6)?))
}

/// Replace the Windows user name in paths (`C:\Users\<name>\` → `C:\Users\<user>\`).
pub fn redact(line: &str) -> String {
    USER_DIR.replace_all(line, "${1}<user>").into_owned()
}

/// The log that was being written at `at_ms`: the latest one that started before it.
pub fn log_for(logs_dir: &Path, at_ms: i64) -> Option<PathBuf> {
    let mut best: Option<(i64, PathBuf)> = None;
    for e in std::fs::read_dir(logs_dir).ok()?.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let Some(start) = log_start_from_name(&name) else { continue };
        if start <= at_ms && best.as_ref().is_none_or(|(b, _)| start > *b) {
            best = Some((start, e.path()));
        }
    }
    let (_, path) = best?;
    // A log that stopped long before the crash belongs to an earlier launch.
    let modified = std::fs::metadata(&path).ok()?.modified().ok()?;
    let modified_ms = modified.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as i64;
    (modified_ms + 10 * 60_000 >= at_ms).then_some(path)
}

/// Last `TAIL_LINES` lines written up to `at_ms` (+ slack), with user names redacted.
pub fn tail_before(text: &str, file_start_ms: i64, at_ms: i64) -> Vec<String> {
    // Wall time of a `[ms]` stamp = BEGIN time + (stamp - BEGIN stamp); without a BEGIN line the
    // file name time is used for stamp 0.
    let mut base: Option<(i64, i64)> = None; // (stamp_ms, utc_ms)
    for line in text.lines().take(50) {
        if let Some(c) = BEGIN.captures(line) {
            let (Some(mo), Ok(stamp)) = (month(&c[2]), c[1].parse::<i64>()) else { continue };
            let n = |i: usize| c[i].parse::<i64>().unwrap_or(0);
            base = Some((stamp, utc_ms(n(7), mo, n(3), n(4), n(5), n(6))));
            break;
        }
    }
    let (stamp0, utc0) = base.unwrap_or((0, file_start_ms));
    let limit = at_ms + SLACK_MS;
    let mut kept: Vec<&str> = Vec::new();
    for line in text.lines() {
        if let Some(c) = STAMP.captures(line) {
            if let Ok(stamp) = c[1].parse::<i64>() {
                if utc0 + (stamp - stamp0) > limit {
                    break;
                }
            }
        }
        kept.push(line);
    }
    let start = kept.len().saturating_sub(TAIL_LINES);
    kept[start..].iter().map(|l| redact(l)).collect()
}

/// Find the log covering `at_ms` and return `(file name, tail)`.
pub fn crash_tail(logs_dir: &Path, at_ms: i64) -> Option<(String, Vec<String>)> {
    let path = log_for(logs_dir, at_ms)?;
    let name = path.file_name()?.to_string_lossy().to_string();
    let start = log_start_from_name(&name)?;
    let bytes = std::fs::read(&path).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    Some((name, tail_before(&text, start, at_ms)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_dates() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(utc_ms(2026, 12, 15, 14, 32, 28), 1_797_345_148_000);
        assert_eq!(log_start_from_name("CitizenFX_log_2026-12-15T143228.log"), Some(1_797_345_148_000));
        assert_eq!(log_start_from_name("other.log"), None);
    }

    #[test]
    fn tail_stops_at_crash_time() {
        let start = utc_ms(2026, 1, 2, 10, 0, 0);
        let mut text = String::from("[       400] [    DumpServer]   1/ DumpServer is active and waiting.\n");
        text.push_str("[       422] [         FiveM]   MainThrd/ --- BEGIN LOGGING AT Fri Jan  2 10:00:00 2026 ---\n");
        for i in 0..400 {
            // one line per second after start
            text.push_str(&format!("[{:>10}] [  FiveM_GTAProcess]  MainThrd/ line {i}\n", 422 + i * 1000));
        }
        // crash at second 300 -> lines up to 300 + 5 s slack
        let tail = tail_before(&text, start, start + 300_000);
        assert_eq!(tail.len(), TAIL_LINES);
        assert!(tail.last().unwrap().ends_with("line 305"), "{:?}", tail.last());
    }

    #[test]
    fn redacts_user_names() {
        assert_eq!(redact(r#"hello from "C:\Users\someone\AppData\Local\FiveM\FiveM.exe""#), r#"hello from "C:\Users\<user>\AppData\Local\FiveM\FiveM.exe""#);
        assert_eq!(redact("c:/users/Bob/x"), "c:/users/<user>/x");
    }

    #[test]
    fn picks_the_log_that_covers_the_crash() {
        let dir = tempfile::tempdir().unwrap();
        for n in ["CitizenFX_log_2026-01-01T100000.log", "CitizenFX_log_2026-01-02T100000.log"] {
            std::fs::write(dir.path().join(n), "x\n").unwrap();
        }
        // mtime is "now" so the freshness check passes for any past crash time.
        let at = utc_ms(2026, 1, 2, 11, 0, 0);
        let p = log_for(dir.path(), at).unwrap();
        assert!(p.ends_with("CitizenFX_log_2026-01-02T100000.log"));
        assert!(log_for(dir.path(), utc_ms(2025, 1, 1, 0, 0, 0)).is_none());
    }
}
