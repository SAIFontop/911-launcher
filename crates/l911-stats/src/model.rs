//! Types shared by the database, the aggregates and the IPC commands (SYSTEM.md 2.7).
//! Timestamps are Unix milliseconds, durations seconds.

use serde::{Deserialize, Serialize};
use specta::Type;

pub const DAY_MS: i64 = 86_400_000;

/// Time window of every query.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum StatsRange {
    Week,
    Month,
    Quarter,
    Year,
    All,
}

impl StatsRange {
    pub fn span_ms(self) -> Option<i64> {
        match self {
            StatsRange::Week => Some(7 * DAY_MS),
            StatsRange::Month => Some(30 * DAY_MS),
            StatsRange::Quarter => Some(90 * DAY_MS),
            StatsRange::Year => Some(365 * DAY_MS),
            StatsRange::All => None,
        }
    }

    pub fn window(self, now: i64) -> Window {
        Window { since: self.span_ms().map(|s| now - s), until: now }
    }

    /// The window of equal length right before this one (`None` for `All`).
    pub fn previous(self, now: i64) -> Option<Window> {
        self.span_ms().map(|s| Window { since: Some(now - 2 * s), until: now - s })
    }
}

/// `[since, until]`; `since = None` = from the beginning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub since: Option<i64>,
    pub until: i64,
}

impl Window {
    pub fn all(until: i64) -> Self {
        Window { since: None, until }
    }

    /// Part of `[a, b]` inside the window, in ms (0 when outside).
    pub fn overlap_ms(&self, a: i64, b: i64) -> i64 {
        let lo = self.since.map_or(a, |s| a.max(s));
        let hi = b.min(self.until);
        (hi - lo).max(0)
    }

    pub fn contains(&self, at: i64) -> bool {
        self.since.is_none_or(|s| at >= s) && at <= self.until
    }
}

/// Why a play session ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum EndReason {
    /// The game closed normally.
    Exit,
    /// The game crashed during the session.
    Crash,
    /// Joined another server in the same game session (SYSTEM.md 2.7: the session splits).
    ServerChange,
    /// Left the server; the game kept running.
    Disconnect,
    /// The launcher was closed while the game ran and the game was gone when it came back:
    /// the session ends at the last moment the launcher saw it.
    Lost,
}

impl EndReason {
    pub fn as_str(self) -> &'static str {
        match self {
            EndReason::Exit => "exit",
            EndReason::Crash => "crash",
            EndReason::ServerChange => "server_change",
            EndReason::Disconnect => "disconnect",
            EndReason::Lost => "lost",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "exit" => EndReason::Exit,
            "crash" => EndReason::Crash,
            "server_change" => EndReason::ServerChange,
            "disconnect" => EndReason::Disconnect,
            "lost" => EndReason::Lost,
            _ => return None,
        })
    }
}

/// One row of `play_sessions`: one game run on one server. A game run that visits two servers
/// is two sessions with the same `game_id`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Session {
    pub id: i64,
    /// Id of the first session of the same game run.
    pub game_id: i64,
    pub started_at: i64,
    /// `None` while the session is running.
    pub ended_at: Option<i64>,
    /// Up to `ended_at`, or up to now for a running session.
    pub duration_s: i64,
    pub server_key: Option<String>,
    pub server_name: Option<String>,
    pub endpoint: Option<String>,
    pub profile_id: Option<String>,
    pub build: Option<u32>,
    pub avg_fps: Option<f32>,
    pub low1: Option<f32>,
    pub avg_ping: Option<f32>,
    pub crashed: bool,
    pub end_reason: Option<EndReason>,
    /// Mods active when the session started.
    pub mods: Vec<String>,
}

impl Session {
    pub fn end_or(&self, now: i64) -> i64 {
        self.ended_at.unwrap_or(now).max(self.started_at)
    }
}

/// One crash as stats knows it: live (`CrashDetected`) or imported from the crash section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct CrashRecord {
    pub crash_id: String,
    pub at: i64,
    pub session_id: Option<i64>,
    pub server_key: Option<String>,
    pub server_name: Option<String>,
    pub profile_id: Option<String>,
    pub build: Option<u32>,
    pub mods: Vec<String>,
    pub signature: Option<String>,
    /// `live` or `import`.
    pub source: String,
}

/// A crash handed over by the UI from the crash section's public `list` command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct CrashImport {
    pub crash_id: String,
    pub at: i64,
    pub signature: Option<String>,
    pub server_key: Option<String>,
    pub server_name: Option<String>,
    pub build: Option<u32>,
    pub profile_id: Option<String>,
    #[serde(default)]
    pub mods: Vec<String>,
}

/// One past stay on a server, from the servers section's public `connections(since, until)`
/// (passed in by the UI, the same way as crash history).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ConnectionImport {
    pub connected_at: i64,
    /// `None` = still connected; such a row is left to the live recorder.
    pub disconnected_at: Option<i64>,
    /// servers' own reason: `game_exited`, `log_end`, `lost`, `reconnect` or the client's text.
    pub reason: Option<String>,
    pub endpoint: Option<String>,
    pub server_key: Option<String>,
    pub server_name: Option<String>,
    pub build: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ConnectionImportReport {
    pub received: u32,
    /// New sessions backfilled.
    pub added: u32,
    /// Already covered by a recorded session (or still live, or older than the last clear).
    pub skipped: u32,
    /// Imported crashes that now belong to a backfilled session.
    pub crashes_linked: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ImportReport {
    pub received: u32,
    /// New crashes stored.
    pub added: u32,
    /// Crashes that fell inside a recorded session (the session is now marked crashed).
    pub linked: u32,
    /// Known crashes whose missing fields were filled in.
    pub updated: u32,
}

/// Sessions since the last crash.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct Streak {
    /// Sessions that started after the last crash (all of them when there was never a crash).
    pub sessions: u32,
    /// Play time in those sessions.
    pub play_s: i64,
    pub last_crash_at: Option<i64>,
    /// Longest run of sessions without a crash, ever.
    pub best: u32,
    /// The last (up to) 24 sessions, oldest first: `true` = crashed.
    pub recent: Vec<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Summary {
    pub range: StatsRange,
    pub since: Option<i64>,
    pub until: i64,
    pub play_s: i64,
    /// Play time of the window just before (`None` for `All`).
    pub prev_play_s: Option<i64>,
    pub sessions: u32,
    pub prev_sessions: Option<u32>,
    pub game_runs: u32,
    pub servers: u32,
    pub crashes: u32,
    pub longest_s: i64,
    pub avg_session_s: i64,
    /// Average over sessions with performance data, weighted by duration.
    pub avg_fps: Option<f32>,
    pub low1: Option<f32>,
    pub avg_ping: Option<f32>,
    pub prev_avg_fps: Option<f32>,
    /// Across all time, not only the window.
    pub streak: Streak,
    pub first_at: Option<i64>,
    pub last_at: Option<i64>,
    /// The most played server in the window.
    pub top_server: Option<ServerAgg>,
    pub live: Option<Session>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ServerAgg {
    /// `None` = sessions with no server (main menu, story mode).
    pub server_key: Option<String>,
    pub server_name: Option<String>,
    pub endpoint: Option<String>,
    pub play_s: i64,
    pub sessions: u32,
    pub crashes: u32,
    pub avg_fps: Option<f32>,
    pub avg_ping: Option<f32>,
    pub last_played: i64,
    /// Share of the window's play time, 0–1.
    pub share: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct BuildAgg {
    pub build: Option<u32>,
    pub play_s: i64,
    pub sessions: u32,
    pub crashes: u32,
    pub avg_fps: Option<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Bucket {
    Day,
    Week,
}

/// Play time of one local day or week (Monday first). Sessions across midnight are split.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PeriodAgg {
    /// Local midnight that starts the bucket, as Unix ms.
    pub start: i64,
    pub play_s: i64,
    /// Sessions that started in the bucket.
    pub sessions: u32,
    pub crashes: u32,
    pub avg_fps: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Period {
    pub bucket: Bucket,
    /// Every bucket of the window, empty ones included (none before the first session for `All`).
    pub points: Vec<PeriodAgg>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Factor {
    Server,
    Profile,
    Mod,
    Build,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct FactorRow {
    pub factor: Factor,
    pub value: String,
    /// Display name when known (server name).
    pub label: Option<String>,
    pub crashes: u32,
    /// Sessions with this factor in the window.
    pub sessions: u32,
    /// Crashes per session (`crashes / sessions`; `crashes` when no session is known).
    pub rate: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct CrashesBreakdown {
    pub total: u32,
    /// Crashes that happened inside a recorded session.
    pub in_sessions: u32,
    pub by_server: Vec<FactorRow>,
    pub by_profile: Vec<FactorRow>,
    pub by_mod: Vec<FactorRow>,
    pub by_build: Vec<FactorRow>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PerfPoint {
    pub session_id: i64,
    pub at: i64,
    pub server_key: Option<String>,
    pub avg_fps: Option<f32>,
    pub low1: Option<f32>,
    pub avg_ping: Option<f32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct EventFilter {
    /// Event types (`GameStarted`, …); empty = all.
    #[serde(default)]
    pub kinds: Vec<String>,
    pub since: Option<i64>,
    pub until: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct PageReq {
    pub offset: u32,
    pub limit: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct EventRow {
    pub id: i64,
    pub at: i64,
    pub kind: String,
    /// The event's `data` object as JSON.
    pub payload_json: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct EventsPage {
    pub rows: Vec<EventRow>,
    pub total: u32,
    /// Every kind present in the log (for the filter), with counts.
    pub kinds: Vec<KindCount>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct KindCount {
    pub kind: String,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct StatsStatus {
    /// Listening to the event bus.
    pub recording: bool,
    pub live: Option<Session>,
    pub sessions: u32,
    pub events: u32,
    pub crashes: u32,
    pub imported_crashes: u32,
    pub first_at: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    Csv,
    Json,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ExportResult {
    pub path: String,
    pub bytes: f64,
    pub sessions: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ClearReport {
    pub sessions: u32,
    pub events: u32,
    pub crashes: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows() {
        let now = 100 * DAY_MS;
        let w = StatsRange::Week.window(now);
        assert_eq!(w.since, Some(93 * DAY_MS));
        assert_eq!(StatsRange::Week.previous(now).unwrap(), Window { since: Some(86 * DAY_MS), until: 93 * DAY_MS });
        assert_eq!(StatsRange::All.window(now).since, None);
        assert!(StatsRange::All.previous(now).is_none());
        assert_eq!(w.overlap_ms(92 * DAY_MS, 94 * DAY_MS), DAY_MS);
        assert_eq!(w.overlap_ms(0, DAY_MS), 0);
        assert_eq!(w.overlap_ms(99 * DAY_MS, 101 * DAY_MS), DAY_MS);
        for r in ["exit", "crash", "server_change", "disconnect", "lost"] {
            assert_eq!(EndReason::parse(r).unwrap().as_str(), r);
        }
    }
}
