//! CitizenFX log tailing (SYSTEM.md 2.1.3 layer 2). Read-only: follows the newest
//! `FiveM.app\logs\CitizenFX_log_*.log` from the last read position and notices new files.
//! Line formats: docs/findings/servers.md §4, patterns: rules/log_patterns.json.

use crate::model::ConnectionState;
use crate::rules::{LogKind, LogRules};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// One thing a log line says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogSignal {
    /// `fivem://connect/<target>` the client was started with.
    Target(String),
    Build(u32),
    Connecting,
    Connected { onesync: Option<bool>, verified: bool },
    Error(String),
    Disconnected(Option<String>),
}

/// Splits a line with the `line` regex and matches every pattern against its message.
pub fn parse_line(rules: &LogRules, line: &str) -> Vec<LogSignal> {
    let line = line.trim_end_matches(['\r', '\n']);
    let Some(caps) = rules.line.captures(line) else {
        return Vec::new();
    };
    let Some(msg) = caps.name("msg").map(|m| m.as_str()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for p in &rules.patterns {
        let Some(c) = p.regex.captures(msg) else { continue };
        let group = |n: &str| c.name(n).map(|m| m.as_str().trim().to_string());
        let sig = match p.kind {
            LogKind::Target => match group("target") {
                Some(t) if !t.is_empty() => LogSignal::Target(t),
                _ => continue,
            },
            LogKind::Build => match group("build").and_then(|b| b.parse().ok()) {
                Some(b) => LogSignal::Build(b),
                None => continue,
            },
            LogKind::Connecting => LogSignal::Connecting,
            LogKind::Connected => {
                let onesync = group("policy").map(|p| p.contains("[onesync]"));
                LogSignal::Connected { onesync, verified: p.verified }
            }
            LogKind::Error => LogSignal::Error(group("reason").unwrap_or_default()),
            LogKind::Disconnected => LogSignal::Disconnected(group("reason").filter(|r| !r.is_empty())),
        };
        out.push(sig);
    }
    out
}

/// What a session change means for the event bus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnEvent {
    Connected { target: Option<String>, build: Option<u32>, onesync: Option<bool> },
    Disconnected { target: Option<String>, reason: Option<String> },
    /// Connection refused before it was established (not a disconnect).
    Failed { target: Option<String>, reason: String },
}

/// Connection state reconstructed from the log of one FiveM session.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Session {
    pub target: Option<String>,
    pub build: Option<u32>,
    pub onesync: Option<bool>,
    pub state: Option<ConnectionState>,
}

impl Session {
    pub fn is_connected(&self) -> bool {
        self.state == Some(ConnectionState::Connected)
    }

    fn drop_connection(&mut self, reason: &str) -> Option<ConnEvent> {
        let was = self.is_connected();
        self.state = None;
        was.then(|| ConnEvent::Disconnected { target: self.target.clone(), reason: Some(reason.to_string()) })
    }

    pub fn feed(&mut self, sig: LogSignal) -> Vec<ConnEvent> {
        let mut out = Vec::new();
        match sig {
            LogSignal::Target(t) => {
                if self.target.as_deref() != Some(t.as_str()) {
                    out.extend(self.drop_connection("reconnect"));
                    self.target = Some(t);
                    self.onesync = None;
                }
            }
            LogSignal::Build(b) => self.build = Some(b),
            LogSignal::Connecting => {
                out.extend(self.drop_connection("reconnect"));
                self.state = Some(ConnectionState::Connecting);
            }
            LogSignal::Connected { onesync, .. } => {
                if onesync.is_some() {
                    self.onesync = onesync;
                }
                if !self.is_connected() {
                    self.state = Some(ConnectionState::Connected);
                    out.push(ConnEvent::Connected { target: self.target.clone(), build: self.build, onesync: self.onesync });
                }
            }
            LogSignal::Error(reason) => {
                if self.is_connected() {
                    self.state = None;
                    out.push(ConnEvent::Disconnected { target: self.target.clone(), reason: Some(reason) });
                } else if self.state == Some(ConnectionState::Connecting) {
                    self.state = None;
                    out.push(ConnEvent::Failed { target: self.target.clone(), reason });
                }
            }
            LogSignal::Disconnected(reason) => {
                if self.is_connected() {
                    self.state = None;
                    out.push(ConnEvent::Disconnected { target: self.target.clone(), reason });
                }
            }
        }
        out
    }

    /// The log ended for good (game exited, new file): close any open connection.
    pub fn end(&mut self, reason: &str) -> Option<ConnEvent> {
        let ev = self.drop_connection(reason);
        *self = Session::default();
        ev
    }
}

/// Follows the newest CitizenFX log file.
pub struct LogTailer {
    dir: PathBuf,
    file: Option<PathBuf>,
    offset: u64,
    partial: Vec<u8>,
}

/// Result of one poll.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Tail {
    /// A different (newer) log file is being followed since this poll.
    pub new_file: bool,
    pub lines: Vec<String>,
}

/// Upper bound for one read, so a huge log never blocks the loop.
const MAX_READ: u64 = 4 * 1024 * 1024;

impl LogTailer {
    pub fn new(dir: PathBuf) -> Self {
        LogTailer { dir, file: None, offset: 0, partial: Vec::new() }
    }

    pub fn current(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    /// Newest `CitizenFX_log_<timestamp>.log` (names sort by time).
    pub fn newest(dir: &Path) -> Option<PathBuf> {
        std::fs::read_dir(dir)
            .ok()?
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_str()?.to_string();
                (name.starts_with("CitizenFX_log_") && name.ends_with(".log")).then(|| e.path())
            })
            .max_by(|a, b| a.file_name().cmp(&b.file_name()))
    }

    pub fn poll(&mut self) -> std::io::Result<Tail> {
        let mut tail = Tail::default();
        let Some(newest) = Self::newest(&self.dir) else {
            return Ok(tail);
        };
        if self.file.as_deref() != Some(newest.as_path()) {
            tail.new_file = true;
            self.file = Some(newest.clone());
            self.offset = 0;
            self.partial.clear();
        }
        let mut f = std::fs::File::open(&newest)?;
        let len = f.metadata()?.len();
        if len < self.offset {
            // Rewritten from the start.
            self.offset = 0;
            self.partial.clear();
        }
        if len == self.offset {
            return Ok(tail);
        }
        f.seek(SeekFrom::Start(self.offset))?;
        let mut buf = Vec::new();
        f.take(MAX_READ).read_to_end(&mut buf)?;
        self.offset += buf.len() as u64;
        self.partial.extend_from_slice(&buf);
        if let Some(last_nl) = self.partial.iter().rposition(|b| *b == b'\n') {
            let complete: Vec<u8> = self.partial.drain(..=last_nl).collect();
            tail.lines = String::from_utf8_lossy(&complete).lines().map(|l| l.trim_end_matches('\r').to_string()).collect();
        }
        Ok(tail)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::Rules;

    fn run(log: &str) -> (Session, Vec<ConnEvent>) {
        let rules = Rules::builtin().logs;
        let mut s = Session::default();
        let mut ev = Vec::new();
        for line in log.lines() {
            for sig in parse_line(&rules, line) {
                ev.extend(s.feed(sig));
            }
        }
        (s, ev)
    }

    #[test]
    fn anonymised_real_connect_log_gives_server_connected() {
        let (s, ev) = run(include_str!("../tests/fixtures/citizenfx_connect.log"));
        assert_eq!(
            ev,
            vec![ConnEvent::Connected { target: Some("203.0.113.10:30120".into()), build: Some(3095), onesync: Some(true) }]
        );
        assert!(s.is_connected());
    }

    #[test]
    fn rejected_connection_is_a_failure_not_a_disconnect() {
        let (s, ev) = run(include_str!("../tests/fixtures/citizenfx_rejected.log"));
        assert_eq!(
            ev,
            vec![ConnEvent::Failed { target: Some("198.51.100.20:30120".into()), reason: "Connection rejected by server: You are not on the allowlist.".into() }]
        );
        assert_eq!(s.state, None);
    }

    #[test]
    fn browser_join_has_no_address_but_a_build() {
        let (s, ev) = run(include_str!("../tests/fixtures/citizenfx_browser_join.log"));
        assert!(ev.is_empty());
        assert_eq!((s.target.as_deref(), s.build, s.state), (None, Some(3258), Some(ConnectionState::Connecting)));
    }

    #[test]
    fn disconnects_after_connected() {
        let rules = Rules::builtin().logs;
        let mut s = Session::default();
        for line in include_str!("../tests/fixtures/citizenfx_connect.log").lines() {
            for sig in parse_line(&rules, line) {
                s.feed(sig);
            }
        }
        let err = "[     99000] [b3258_GTAProce]  UV loop: httpClient/ OnConnectionError: Server shutting down.";
        let ev: Vec<_> = parse_line(&rules, err).into_iter().flat_map(|sig| s.feed(sig)).collect();
        assert_eq!(ev, vec![ConnEvent::Disconnected { target: Some("203.0.113.10:30120".into()), reason: Some("Server shutting down.".into()) }]);
        // end() on an idle session says nothing
        assert_eq!(s.end("game_exited"), None);
    }

    #[test]
    fn noise_and_unknown_lines_are_ignored() {
        let rules = Rules::builtin().logs;
        assert!(parse_line(&rules, "").is_empty());
        assert!(parse_line(&rules, "not a log line").is_empty());
        assert!(parse_line(&rules, "[  1] [ FiveM]  MainThrd/ Loading content XML: x.xml").is_empty());
        // a target with characters core would refuse is not taken
        assert!(parse_line(&rules, "[  1] [ FiveM]  MainThrd/ hello from \"x\" \"fivem://connect/a b\"")
            .iter()
            .all(|s| !matches!(s, LogSignal::Target(_))));
    }

    #[test]
    fn tailer_reads_incrementally_and_follows_new_files() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("CitizenFX_log_2026-12-15T140439.log");
        std::fs::write(&first, "line one\nline tw").unwrap();
        let mut t = LogTailer::new(dir.path().to_path_buf());
        let r = t.poll().unwrap();
        assert!(r.new_file);
        assert_eq!(r.lines, vec!["line one"]);
        assert_eq!(t.poll().unwrap(), Tail::default(), "nothing new");
        let mut f = std::fs::OpenOptions::new().append(true).open(&first).unwrap();
        std::io::Write::write_all(&mut f, b"o\r\nthree\n").unwrap();
        let r = t.poll().unwrap();
        assert!(!r.new_file);
        assert_eq!(r.lines, vec!["line two", "three"]);
        std::fs::write(dir.path().join("CitizenFX_log_2026-12-16T090000.log"), "fresh\n").unwrap();
        std::fs::write(dir.path().join("other.log"), "ignored\n").unwrap();
        let r = t.poll().unwrap();
        assert!(r.new_file);
        assert_eq!(r.lines, vec!["fresh"]);
        assert!(t.current().unwrap().ends_with("CitizenFX_log_2026-12-16T090000.log"));
    }
}
