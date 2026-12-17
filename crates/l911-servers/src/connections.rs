//! Connection history (`servers.connections`): one row per stay on a server.
//!
//! Two sources, one table (`connections` in servers.db):
//! - **live**: written while the launcher runs, from the same CitizenFX log signals that publish
//!   `ServerConnected` / `ServerDisconnected`, with a `last_seen_at` heartbeat from the ping loop.
//! - **log**: a one-time, read-only import of the CitizenFX logs FiveM already wrote
//!   (`FiveM.app\logs\CitizenFX_log_<UTC yyyy-mm-ddTHHMMSS>.log`). Each line starts with
//!   `[<ms>]` = milliseconds since the file was created (verified on this machine: file name +
//!   last line's ms = the file's mtime, docs/findings/followups.md), so log times are exact.
//!
//! A log row that overlaps a row already stored is skipped, so live rows and imports never count
//! the same stay twice, and an import can run again safely.

use crate::logs::{parse_line, ConnEvent, Session};
use crate::rules::LogRules;
use chrono::NaiveDateTime;

/// One stay on a server reconstructed from a finished log file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogConnection {
    /// `ip:port` or `cfx.re/join/<code>` the client was started with; `None` for joins from
    /// FiveM's own browser, where the log names no address.
    pub target: Option<String>,
    pub build: Option<u32>,
    pub connected_at: i64,
    pub disconnected_at: i64,
    pub reason: Option<String>,
}

/// Start of a `CitizenFX_log_2026-12-15T140439.log` file, Unix ms (the name is UTC).
pub fn log_file_start_ms(file_name: &str) -> Option<i64> {
    let stamp = file_name.strip_prefix("CitizenFX_log_")?.strip_suffix(".log")?;
    let t = NaiveDateTime::parse_from_str(stamp, "%Y-%m-%dT%H%M%S").ok()?;
    Some(t.and_utc().timestamp_millis())
}

/// The `[<ms>]` prefix of a log line.
pub fn line_ms(rules: &LogRules, line: &str) -> Option<i64> {
    rules.line.captures(line.trim_end_matches(['\r', '\n']))?.name("ms")?.as_str().parse().ok()
}

/// Every stay on a server in one complete log file. A connection still open when the file ends
/// (game closed or crashed) ends at the file's last timestamped line with reason `log_end`.
pub fn connections_from_log(rules: &LogRules, text: &str, start_ms: i64) -> Vec<LogConnection> {
    let mut session = Session::default();
    let mut out = Vec::new();
    let mut open: Option<LogConnection> = None;
    let mut last_ms = 0i64;
    for line in text.lines() {
        let ms = line_ms(rules, line).unwrap_or(last_ms).max(last_ms);
        last_ms = ms;
        for sig in parse_line(rules, line) {
            for ev in session.feed(sig) {
                match ev {
                    ConnEvent::Connected { target, build, .. } => {
                        if let Some(mut prev) = open.take() {
                            prev.disconnected_at = start_ms + ms;
                            prev.reason.get_or_insert_with(|| "reconnect".into());
                            out.push(prev);
                        }
                        open = Some(LogConnection { target, build, connected_at: start_ms + ms, disconnected_at: start_ms + ms, reason: None });
                    }
                    ConnEvent::Disconnected { reason, .. } => {
                        if let Some(mut c) = open.take() {
                            c.disconnected_at = start_ms + ms;
                            c.reason = reason;
                            out.push(c);
                        }
                    }
                    ConnEvent::Failed { .. } => {}
                }
            }
        }
    }
    if let Some(mut c) = open.take() {
        c.disconnected_at = start_ms + last_ms;
        c.reason = Some("log_end".into());
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::Rules;

    #[test]
    fn file_names_are_utc() {
        assert_eq!(log_file_start_ms("CitizenFX_log_2026-12-15T140439.log"), Some(1_797_343_479_000));
        assert_eq!(log_file_start_ms("CitizenFX_log_2026-12-15.log"), None);
        assert_eq!(log_file_start_ms("other.log"), None);
    }

    #[test]
    fn connect_fixture_gives_one_stay_until_the_last_line() {
        let rules = Rules::builtin().logs;
        let text = include_str!("../tests/fixtures/citizenfx_connect.log");
        let start = 1_000_000;
        let rows = connections_from_log(&rules, text, start);
        assert_eq!(rows.len(), 1);
        let c = &rows[0];
        assert_eq!(c.target.as_deref(), Some("203.0.113.10:30120"));
        assert_eq!(c.build, Some(3095));
        // `Server feature policy is …` is the connect signal (ms 28547 in the fixture).
        assert_eq!(c.connected_at, start + 28_547);
        let last = text.lines().filter_map(|l| line_ms(&rules, l)).max().unwrap();
        assert_eq!((c.disconnected_at, c.reason.as_deref()), (start + last, Some("log_end")));
    }

    #[test]
    fn disconnect_and_reconnect_split_stays() {
        let rules = Rules::builtin().logs;
        let mut text = include_str!("../tests/fixtures/citizenfx_connect.log").to_string();
        text.push_str("[     90000] [b3258_GTAProce]  UV loop: httpClient/ OnConnectionError: Server shutting down.\n");
        text.push_str("[     95000] [b3258_GTAProce]        CrBrowserMain/ OnConnectionProgress: Requesting server variables...\n");
        text.push_str("[     96000] [b3258_GTAProce]  UV loop: httpClient/ Server feature policy is [onesync]\n");
        text.push_str("[    120000] [b3258_GTAProce]             MainThrd/ shutdown\n");
        let rows = connections_from_log(&rules, &text, 0);
        assert_eq!(rows.len(), 2, "{rows:?}");
        assert_eq!((rows[0].disconnected_at, rows[0].reason.as_deref()), (90_000, Some("Server shutting down.")));
        assert_eq!((rows[1].connected_at, rows[1].disconnected_at), (96_000, 120_000));
    }

    #[test]
    fn rejected_or_browser_joins_without_connect_give_nothing() {
        let rules = Rules::builtin().logs;
        assert!(connections_from_log(&rules, include_str!("../tests/fixtures/citizenfx_rejected.log"), 0).is_empty());
        assert!(connections_from_log(&rules, include_str!("../tests/fixtures/citizenfx_browser_join.log"), 0).is_empty());
    }
}
