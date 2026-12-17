//! Rule files (SYSTEM.md part 3): `frameworks.json`, `proxies.json`, `log_patterns.json`.
//!
//! The copies in the repo's `rules/` are compiled in. A newer copy in
//! `%LOCALAPPDATA%\911Launcher\rules\<file>` (written by the self-updater) wins when it parses.

use crate::model::{Framework, FrameworkSource};
use l911_core::events::EndpointKind;
use regex::{Regex, RegexBuilder};
use serde::Deserialize;
use std::collections::HashMap;
use std::net::IpAddr;
use std::path::Path;

pub const FRAMEWORKS_JSON: &str = include_str!("../../../rules/frameworks.json");
pub const PROXIES_JSON: &str = include_str!("../../../rules/proxies.json");
pub const LOG_PATTERNS_JSON: &str = include_str!("../../../rules/log_patterns.json");

#[derive(Debug, thiserror::Error)]
pub enum RulesError {
    #[error("rules json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("rules regex {0}: {1}")]
    Regex(String, regex::Error),
    #[error("rules value: {0}")]
    Value(String),
}

// ---------- frameworks.json ----------

#[derive(Deserialize)]
struct FrameworksFile {
    frameworks: Vec<FrameworkEntry>,
    anticheat: Vec<AnticheatEntry>,
}
#[derive(Deserialize)]
struct FrameworkEntry {
    id: String,
    resources: Vec<String>,
    #[serde(default)]
    tags: Vec<String>,
}
#[derive(Deserialize)]
struct AnticheatEntry {
    id: String,
    resources: Vec<String>,
}

pub struct FrameworkRules {
    frameworks: Vec<(Framework, Vec<Regex>, Vec<String>)>,
    anticheat: Vec<(String, Vec<Regex>)>,
}

fn ci(pattern: &str) -> Result<Regex, RulesError> {
    RegexBuilder::new(pattern).case_insensitive(true).build().map_err(|e| RulesError::Regex(pattern.into(), e))
}

impl FrameworkRules {
    pub fn parse(json: &str) -> Result<Self, RulesError> {
        let f: FrameworksFile = serde_json::from_str(json)?;
        let mut frameworks = Vec::new();
        for e in f.frameworks {
            let fw = Framework::parse(&e.id).ok_or_else(|| RulesError::Value(format!("unknown framework {}", e.id)))?;
            let res = e.resources.iter().map(|p| ci(p)).collect::<Result<Vec<_>, _>>()?;
            frameworks.push((fw, res, e.tags.into_iter().map(|t| t.to_lowercase()).collect()));
        }
        let mut anticheat = Vec::new();
        for e in f.anticheat {
            anticheat.push((e.id, e.resources.iter().map(|p| ci(p)).collect::<Result<Vec<_>, _>>()?));
        }
        Ok(FrameworkRules { frameworks, anticheat })
    }

    /// Framework from resources (reliable); while resources are unknown, from tags (weak).
    pub fn detect(&self, resources: &[String], tags: &[String]) -> (Framework, FrameworkSource) {
        if !resources.is_empty() {
            for (fw, res, _) in &self.frameworks {
                if resources.iter().any(|r| res.iter().any(|re| re.is_match(r))) {
                    return (*fw, FrameworkSource::Resources);
                }
            }
            return (Framework::Standalone, FrameworkSource::Resources);
        }
        for (fw, _, tag_hints) in &self.frameworks {
            if tags.iter().any(|t| tag_hints.iter().any(|h| t.eq_ignore_ascii_case(h))) {
                return (*fw, FrameworkSource::Tags);
            }
        }
        (Framework::Unknown, FrameworkSource::None)
    }

    pub fn anticheat(&self, resources: &[String]) -> Vec<String> {
        self.anticheat
            .iter()
            .filter(|(_, res)| resources.iter().any(|r| res.iter().any(|re| re.is_match(r))))
            .map(|(id, _)| id.clone())
            .collect()
    }

    pub fn is_anticheat_resource(&self, resource: &str) -> bool {
        self.anticheat.iter().any(|(_, res)| res.iter().any(|re| re.is_match(resource)))
    }

    pub fn is_framework_resource(&self, fw: Framework, resource: &str) -> bool {
        self.frameworks.iter().any(|(f, res, _)| *f == fw && res.iter().any(|re| re.is_match(resource)))
    }
}

// ---------- proxies.json ----------

#[derive(Deserialize)]
struct ProxiesFile {
    relay_hosts: Vec<String>,
    proxy_hosts: Vec<String>,
    url_default: String,
    proxy_cidrs: Vec<String>,
    proxy_asns: Vec<AsnEntry>,
}
#[derive(Deserialize)]
struct AsnEntry {
    asn: u32,
    name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cidr {
    pub net: IpAddr,
    pub prefix: u8,
}

impl Cidr {
    pub fn parse(s: &str) -> Option<Cidr> {
        let (ip, p) = s.split_once('/')?;
        let net: IpAddr = ip.parse().ok()?;
        let prefix: u8 = p.parse().ok()?;
        let max = if net.is_ipv4() { 32 } else { 128 };
        (prefix <= max).then_some(Cidr { net, prefix })
    }
    pub fn contains(&self, ip: IpAddr) -> bool {
        match (self.net, ip) {
            (IpAddr::V4(n), IpAddr::V4(a)) => {
                let mask = if self.prefix == 0 { 0 } else { u32::MAX << (32 - self.prefix) };
                (u32::from(n) & mask) == (u32::from(a) & mask)
            }
            (IpAddr::V6(n), IpAddr::V6(a)) => {
                let mask = if self.prefix == 0 { 0 } else { u128::MAX << (128 - self.prefix) };
                (u128::from(n) & mask) == (u128::from(a) & mask)
            }
            _ => false,
        }
    }
}

pub struct ProxyRules {
    pub relay_hosts: Vec<String>,
    pub proxy_hosts: Vec<String>,
    pub url_default: EndpointKind,
    pub cidrs: Vec<Cidr>,
    pub asns: HashMap<u32, String>,
}

impl ProxyRules {
    pub fn parse(json: &str) -> Result<Self, RulesError> {
        let f: ProxiesFile = serde_json::from_str(json)?;
        let url_default = match f.url_default.as_str() {
            "relay" => EndpointKind::Relay,
            "cdn_proxy" => EndpointKind::CdnProxy,
            "direct" => EndpointKind::Direct,
            other => return Err(RulesError::Value(format!("url_default {other}"))),
        };
        let cidrs = f
            .proxy_cidrs
            .iter()
            .map(|c| Cidr::parse(c).ok_or_else(|| RulesError::Value(format!("cidr {c}"))))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(ProxyRules {
            relay_hosts: f.relay_hosts.into_iter().map(|h| h.to_lowercase()).collect(),
            proxy_hosts: f.proxy_hosts.into_iter().map(|h| h.to_lowercase()).collect(),
            url_default,
            cidrs,
            asns: f.proxy_asns.into_iter().map(|a| (a.asn, a.name)).collect(),
        })
    }

    /// Host equals `suffix` or is a subdomain of it.
    pub fn host_matches(host: &str, suffix: &str) -> bool {
        host == suffix || host.ends_with(&format!(".{suffix}"))
    }
    pub fn relay_host(&self, host: &str) -> Option<&str> {
        self.relay_hosts.iter().find(|s| Self::host_matches(host, s)).map(|s| s.as_str())
    }
    pub fn proxy_host(&self, host: &str) -> Option<&str> {
        self.proxy_hosts.iter().find(|s| Self::host_matches(host, s)).map(|s| s.as_str())
    }
    pub fn proxy_cidr(&self, ip: IpAddr) -> bool {
        self.cidrs.iter().any(|c| c.contains(ip))
    }
}

// ---------- log_patterns.json ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogKind {
    Target,
    Build,
    Connecting,
    Connected,
    Error,
    Disconnected,
}

#[derive(Deserialize)]
struct LogFile {
    line: String,
    patterns: Vec<LogPatternEntry>,
}
#[derive(Deserialize)]
struct LogPatternEntry {
    id: String,
    kind: LogKind,
    regex: String,
    #[serde(default)]
    verified: bool,
}

pub struct LogPattern {
    pub id: String,
    pub kind: LogKind,
    pub regex: Regex,
    pub verified: bool,
}

pub struct LogRules {
    pub line: Regex,
    pub patterns: Vec<LogPattern>,
}

impl LogRules {
    pub fn parse(json: &str) -> Result<Self, RulesError> {
        let f: LogFile = serde_json::from_str(json)?;
        let line = Regex::new(&f.line).map_err(|e| RulesError::Regex(f.line.clone(), e))?;
        let patterns = f
            .patterns
            .into_iter()
            .map(|p| {
                Ok(LogPattern {
                    regex: Regex::new(&p.regex).map_err(|e| RulesError::Regex(p.regex.clone(), e))?,
                    id: p.id,
                    kind: p.kind,
                    verified: p.verified,
                })
            })
            .collect::<Result<Vec<_>, RulesError>>()?;
        Ok(LogRules { line, patterns })
    }
}

// ---------- loading ----------

pub struct Rules {
    pub frameworks: FrameworkRules,
    pub proxies: ProxyRules,
    pub logs: LogRules,
}

impl Rules {
    /// The compiled-in copies (always valid: checked by tests).
    pub fn builtin() -> Rules {
        Rules {
            frameworks: FrameworkRules::parse(FRAMEWORKS_JSON).expect("rules/frameworks.json"),
            proxies: ProxyRules::parse(PROXIES_JSON).expect("rules/proxies.json"),
            logs: LogRules::parse(LOG_PATTERNS_JSON).expect("rules/log_patterns.json"),
        }
    }

    /// Built-in rules, each replaced by `<dir>/<file>` when that file exists and parses.
    pub fn load(dir: &Path) -> Rules {
        fn read<T>(dir: &Path, name: &str, parse: fn(&str) -> Result<T, RulesError>, fallback: &str) -> T {
            let path = dir.join(name);
            if let Ok(text) = std::fs::read_to_string(&path) {
                match parse(&text) {
                    Ok(v) => return v,
                    Err(e) => tracing::warn!(file = %path.display(), %e, "ignoring updated rules file"),
                }
            }
            parse(fallback).expect("built-in rules")
        }
        Rules {
            frameworks: read(dir, "frameworks.json", FrameworkRules::parse, FRAMEWORKS_JSON),
            proxies: read(dir, "proxies.json", ProxyRules::parse, PROXIES_JSON),
            logs: read(dir, "log_patterns.json", LogRules::parse, LOG_PATTERNS_JSON),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn builtin_rules_parse() {
        let r = Rules::builtin();
        assert!(r.proxies.cidrs.len() > 10);
        assert!(r.logs.patterns.iter().any(|p| p.kind == LogKind::Connected && p.verified));
    }

    #[test]
    fn detects_framework_from_resources() {
        let r = Rules::builtin().frameworks;
        assert_eq!(r.detect(&s(&["oxmysql", "qb-core", "qb-phone"]), &[]), (Framework::QbCore, FrameworkSource::Resources));
        assert_eq!(r.detect(&s(&["qbx_core", "qb-core"]), &[]).0, Framework::Qbox, "Qbox wins over its qb-core bridge");
        assert_eq!(r.detect(&s(&["es_extended", "esx_menu_default"]), &[]).0, Framework::Esx);
        assert_eq!(r.detect(&s(&["vrp", "vrp_mysql"]), &[]).0, Framework::Vrp);
        assert_eq!(r.detect(&s(&["ND_Core"]), &[]).0, Framework::Nd, "case-insensitive");
        assert_eq!(r.detect(&s(&["mapmanager", "chat"]), &[]), (Framework::Standalone, FrameworkSource::Resources));
        // resources unknown → weak tag hint, else Unknown
        assert_eq!(r.detect(&[], &s(&["roleplay", "ESX"])), (Framework::Esx, FrameworkSource::Tags));
        assert_eq!(r.detect(&[], &s(&["roleplay"])), (Framework::Unknown, FrameworkSource::None));
        // resources win over tags
        assert_eq!(r.detect(&s(&["qb-core"]), &s(&["esx"])).0, Framework::QbCore);
    }

    #[test]
    fn detects_anticheat() {
        let r = Rules::builtin().frameworks;
        assert_eq!(r.anticheat(&s(&["FiveGuard", "qb-core", "WaveShield"])), vec!["FiveGuard", "WaveShield"]);
        assert!(r.anticheat(&s(&["qb-core"])).is_empty());
    }

    #[test]
    fn cidr_contains() {
        let c = Cidr::parse("104.16.0.0/13").unwrap();
        assert!(c.contains("104.23.255.1".parse().unwrap()));
        assert!(!c.contains("104.24.0.1".parse().unwrap()));
        let v6 = Cidr::parse("2606:4700::/32").unwrap();
        assert!(v6.contains("2606:4700:10::1".parse().unwrap()));
        assert!(!v6.contains("104.16.0.1".parse().unwrap()));
        assert!(Cidr::parse("1.2.3.4/33").is_none());
    }

    #[test]
    fn override_file_wins_and_broken_file_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("proxies.json"), PROXIES_JSON.replace("\"url_default\": \"relay\"", "\"url_default\": \"cdn_proxy\"")).unwrap();
        std::fs::write(dir.path().join("frameworks.json"), "{ broken").unwrap();
        let r = Rules::load(dir.path());
        assert_eq!(r.proxies.url_default, EndpointKind::CdnProxy);
        assert_eq!(r.frameworks.detect(&s(&["qb-core"]), &[]).0, Framework::QbCore);
    }
}
