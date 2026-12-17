//! Launch and join (SYSTEM.md 1.4).
//!
//! Joining hands `fivem://connect/<target>` to the Windows shell (`explorer.exe <uri>`), which runs the
//! registered protocol handler (`"…\FiveM.exe" "%1"`, findings §1). FiveM must be started by the shell:
//! spawned directly by another process it shows "This application should be launched directly from the
//! shell or a web browser" and exits (found in the first real PLAY, 2026-12-17). No `cmd`, no string
//! command line: the target is validated strictly and passed as one argument.

use crate::error::{CoreError, Result};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::Path;

pub const MAX_TARGET_LEN: usize = 255;

/// A validated join target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum JoinTarget {
    /// `host:port` (IPv4 or DNS name).
    HostPort { host: String, port: u16 },
    /// `[ipv6]:port`
    Ipv6 { addr: String, port: u16 },
    /// `cfx.re/join/<code>`
    CfxJoin { code: String },
}

impl JoinTarget {
    /// Strict validation. Allowed characters: `[A-Za-z0-9.:/_\-\[\]]` only.
    pub fn parse(input: &str) -> Result<JoinTarget> {
        let bad = |why: &str| CoreError::InvalidTarget(why.to_string());
        if input.is_empty() {
            return Err(bad("empty"));
        }
        if input.len() > MAX_TARGET_LEN {
            return Err(bad("too long"));
        }
        if let Some(c) = input.chars().find(|c| !(c.is_ascii_alphanumeric() || ".:/_-[]".contains(*c))) {
            return Err(bad(&format!("character {c:?} is not allowed")));
        }

        if let Some(code) = input.strip_prefix("cfx.re/join/") {
            if code.is_empty() || code.len() > 32 || !code.bytes().all(|b| b.is_ascii_alphanumeric()) {
                return Err(bad("invalid cfx.re join code"));
            }
            return Ok(JoinTarget::CfxJoin { code: code.to_ascii_lowercase() });
        }

        if let Some(rest) = input.strip_prefix('[') {
            let (addr, port) = rest.split_once("]:").ok_or_else(|| bad("expected [ipv6]:port"))?;
            let ip: Ipv6Addr = addr.parse().map_err(|_| bad("invalid IPv6 address"))?;
            return Ok(JoinTarget::Ipv6 { addr: ip.to_string(), port: parse_port(port)? });
        }

        let (host, port) = input.rsplit_once(':').ok_or_else(|| bad("expected host:port"))?;
        let port = parse_port(port)?;
        if host.parse::<Ipv4Addr>().is_ok() || is_hostname(host) {
            return Ok(JoinTarget::HostPort { host: host.to_ascii_lowercase(), port });
        }
        Err(bad("invalid host"))
    }

    /// The canonical target string (`host:port`, `[ipv6]:port`, `cfx.re/join/<code>`).
    pub fn as_target(&self) -> String {
        match self {
            JoinTarget::HostPort { host, port } => format!("{host}:{port}"),
            JoinTarget::Ipv6 { addr, port } => format!("[{addr}]:{port}"),
            JoinTarget::CfxJoin { code } => format!("cfx.re/join/{code}"),
        }
    }

    /// `fivem://connect/<target>`
    pub fn connect_uri(&self) -> String {
        format!("fivem://connect/{}", self.as_target())
    }
}

fn parse_port(s: &str) -> Result<u16> {
    if s.is_empty() || s.len() > 5 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(CoreError::InvalidTarget("invalid port".into()));
    }
    match s.parse::<u16>() {
        Ok(p) if p > 0 => Ok(p),
        _ => Err(CoreError::InvalidTarget("invalid port".into())),
    }
}

/// RFC 1123 host name: dot-separated labels of `[A-Za-z0-9-]`, 1..63 chars, no leading/trailing `-`.
fn is_hostname(h: &str) -> bool {
    !h.is_empty()
        && h.len() <= 253
        && h.split('.').all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

/// Starts FiveM. Abstracted so tests (and preflight) never spawn the real thing.
pub trait Launcher: Send + Sync {
    /// Spawns `exe` with `args` (no shell). Returns the PID.
    fn spawn(&self, exe: &Path, args: &[String]) -> Result<u32>;
}

/// Spawns the real process with `std::process::Command` (arguments are passed as-is, never through a shell).
pub struct ProcessLauncher;

/// Debug builds only: `L911_DRY_LAUNCH=1` makes the launch step refuse to start FiveM, so the whole
/// real pipeline (real install, real server) can be exercised without starting the game.
fn dry_launch() -> bool {
    cfg!(debug_assertions) && std::env::var_os("L911_DRY_LAUNCH").is_some_and(|v| v == "1")
}

impl Launcher for ProcessLauncher {
    fn spawn(&self, exe: &Path, args: &[String]) -> Result<u32> {
        if !exe.is_file() {
            return Err(CoreError::Launch(format!("{} not found", exe.display())));
        }
        if dry_launch() {
            tracing::warn!(exe = %exe.display(), ?args, "L911_DRY_LAUNCH: FiveM not started");
            return Err(CoreError::Launch(format!("dry run (L911_DRY_LAUNCH): would start {} {}", exe.display(), args.join(" "))));
        }
        // FiveM refuses to start when its parent is not the shell or a browser ("This application
        // should be launched directly from the shell or a web browser"). So the shell starts it:
        // `explorer.exe <fivem://connect/...>` hands the URI to the running shell, which runs the
        // registered protocol handler exactly as a click on a join link does. With no target the
        // shell starts FiveM.exe itself. The PID is then the shell's, not FiveM's: 0 is returned and
        // the game watcher picks the real processes up by name.
        let target: std::ffi::OsString = match args {
            [] => exe.as_os_str().to_owned(),
            [uri] if uri.starts_with("fivem://connect/") => uri.into(),
            _ => return Err(CoreError::Launch(format!("unexpected launch arguments: {args:?}"))),
        };
        let windir = std::env::var_os("SystemRoot").map(std::path::PathBuf::from).unwrap_or_else(|| r"C:\Windows".into());
        std::process::Command::new(windir.join("explorer.exe"))
            .arg(target)
            .spawn()
            .map_err(|e| CoreError::Launch(e.to_string()))?;
        Ok(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_the_three_forms() {
        assert_eq!(
            JoinTarget::parse("127.0.0.1:30120").unwrap(),
            JoinTarget::HostPort { host: "127.0.0.1".into(), port: 30120 }
        );
        assert_eq!(
            JoinTarget::parse("Play.Example-RP.com:30120").unwrap().as_target(),
            "play.example-rp.com:30120"
        );
        assert_eq!(JoinTarget::parse("[2001:db8::1]:30120").unwrap().as_target(), "[2001:db8::1]:30120");
        assert_eq!(
            JoinTarget::parse("cfx.re/join/AbC123").unwrap().connect_uri(),
            "fivem://connect/cfx.re/join/abc123"
        );
    }

    #[test]
    fn rejects_injection_and_garbage() {
        let bad = [
            "",
            "1.2.3.4:30120 & calc.exe",
            "1.2.3.4:30120;calc",
            "1.2.3.4:30120|calc",
            "1.2.3.4:30120\" --foo \"",
            "1.2.3.4:30120\ncalc",
            "1.2.3.4:30120`calc`",
            "$(calc):30120",
            "%APPDATA%:30120",
            "host:30120?x=1",
            "-flag:30120",
            "--uninstall",
            "host-:30120",
            "a..b:30120",
            "../../etc:30120",
            "cfx.re/join/../x",
            "cfx.re/join/",
            "cfx.re/join/abc/def",
            "1.2.3.4",
            "1.2.3.4:0",
            "1.2.3.4:65536",
            "1.2.3.4:-1",
            "[::1]",
            "[zz::1]:30120",
            "[::1]:30120]",
            "fivem://connect/1.2.3.4:30120",
            "http://1.2.3.4:30120",
            "ünïcode.com:30120",
            "1.2.3.4:30120\u{0}",
        ];
        for b in bad {
            let e = JoinTarget::parse(b).expect_err(b);
            assert_eq!(e.code(), "core.invalid_target", "{b}");
        }
        assert!(JoinTarget::parse(&format!("{}.com:1", "a".repeat(300))).is_err());
    }
}
