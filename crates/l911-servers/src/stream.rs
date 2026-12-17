//! Master list stream + single-server JSON + `info.json` / `dynamic.json` → [`Server`].
//! Formats verified in docs/findings/servers.md §1–3.

use crate::classify::classify;
use crate::geo::Geo;
use crate::model::{EndpointSource, Framework, FrameworkSource, Server};
use crate::rules::Rules;
use crate::text::{clip, iso, locale_region, parse_iso, strip_codes};
use serde_json::Value;
use std::collections::HashMap;

/// Types generated from `proto/master.proto` by prost-build (see build.rs).
pub mod pb {
    #![allow(clippy::all, missing_docs)]
    include!(concat!(env!("OUT_DIR"), "/master.rs"));
}

/// The FiveM client rejects bigger frames (WorkerSource.worker FrameReader).
pub const MAX_FRAME: usize = 65_535;
/// Only legacy FiveM servers (findings §1: `gta5`, not `rdr3` / `gta5enhanced`).
pub const GAMENAME: &str = "gta5";

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum StreamError {
    #[error("frame of {0} bytes is larger than {MAX_FRAME}")]
    FrameTooLarge(usize),
    #[error("stream ends inside a frame at byte {0}")]
    Truncated(usize),
    #[error("protobuf: {0}")]
    Decode(String),
}

/// Splits the stream into frames: `u32` little-endian length, then the message.
pub struct Frames<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Frames<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Frames { buf, pos: 0 }
    }
}

impl<'a> Iterator for Frames<'a> {
    type Item = Result<&'a [u8], StreamError>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.pos >= self.buf.len() {
            return None;
        }
        let rest = &self.buf[self.pos..];
        if rest.len() < 4 {
            self.pos = self.buf.len();
            return Some(Err(StreamError::Truncated(self.buf.len())));
        }
        let len = u32::from_le_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
        if len > MAX_FRAME {
            self.pos = self.buf.len();
            return Some(Err(StreamError::FrameTooLarge(len)));
        }
        if rest.len() < 4 + len {
            self.pos = self.buf.len();
            return Some(Err(StreamError::Truncated(self.buf.len())));
        }
        self.pos += 4 + len;
        Some(Ok(&rest[4..4 + len]))
    }
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct StreamStats {
    pub frames: u32,
    pub kept: u32,
    pub other_games: u32,
    pub bad_frames: u32,
}

/// Decodes a whole stream body, keeping `gta5` servers. A truncated tail is tolerated
/// (servers before it are kept); undecodable frames are skipped and counted.
pub fn decode_stream(bytes: &[u8]) -> (Vec<pb::Server>, StreamStats) {
    use prost::Message;
    let mut out = Vec::with_capacity(32_000);
    let mut stats = StreamStats::default();
    for frame in Frames::new(bytes) {
        let Ok(frame) = frame else {
            stats.bad_frames += 1;
            break;
        };
        stats.frames += 1;
        match pb::Server::decode(frame) {
            Ok(s) => {
                let game = s.data.as_ref().and_then(|d| d.vars.get("gamename")).map(String::as_str);
                if s.end_point.is_empty() || s.data.is_none() || game != Some(GAMENAME) {
                    stats.other_games += 1;
                    continue;
                }
                stats.kept += 1;
                out.push(s);
            }
            Err(_) => stats.bad_frames += 1,
        }
    }
    (out, stats)
}

/// Rules + geo used to turn raw data into [`Server`]s.
pub struct Enricher<'a> {
    pub rules: &'a Rules,
    pub geo: Option<&'a Geo>,
}

fn nonempty(s: Option<&String>) -> Option<String> {
    s.map(|v| v.trim()).filter(|v| !v.is_empty()).map(str::to_string)
}

fn http_url(s: Option<String>) -> Option<String> {
    s.filter(|u| u.starts_with("https://") || u.starts_with("http://"))
}

fn parse_bool(s: &str) -> Option<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "on" | "yes" => Some(true),
        "false" | "0" | "off" | "no" => Some(false),
        _ => None,
    }
}

pub fn split_tags(s: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in s.split(',') {
        let t = t.trim();
        if t.is_empty() || t.len() > 40 || out.iter().any(|o| o.eq_ignore_ascii_case(t)) {
            continue;
        }
        out.push(t.to_string());
        if out.len() >= 20 {
            break;
        }
    }
    out
}

impl Enricher<'_> {
    fn empty(&self, key: &str, now: i64) -> Server {
        Server {
            key: key.to_string(),
            name_raw: String::new(),
            name_plain: String::new(),
            project_name: None,
            description: None,
            clients: 0,
            max_clients: 0,
            gametype: String::new(),
            mapname: String::new(),
            locale: None,
            country: None,
            tags: Vec::new(),
            resources: Vec::new(),
            server_version: None,
            enforce_build: None,
            pure_level: None,
            onesync: None,
            framework: Framework::Unknown,
            framework_source: FrameworkSource::None,
            anticheat: Vec::new(),
            banner_url: None,
            icon_version: None,
            icon_url: None,
            discord: None,
            connect_endpoints: Vec::new(),
            endpoint: None,
            owner_name: None,
            upvote_power: 0,
            peak_players: None,
            allowlisted: false,
            last_seen: iso(now),
            details_at: None,
        }
    }

    /// Applies server convars (list vars, single API vars or info.json vars).
    pub fn apply_vars(&self, s: &mut Server, vars: &HashMap<String, String>) {
        if let Some(p) = nonempty(vars.get("sv_projectName")) {
            let plain = strip_codes(&p);
            s.project_name = (!plain.is_empty()).then_some(plain);
        }
        if let Some(d) = nonempty(vars.get("sv_projectDesc")) {
            s.description = Some(clip(&strip_codes(&d), 300));
        }
        if let Some(l) = nonempty(vars.get("locale")) {
            s.locale = Some(l);
        }
        if let Some(t) = vars.get("tags") {
            s.tags = split_tags(t);
        }
        if let Some(b) = vars.get("sv_enforceGameBuild").and_then(|v| v.trim().parse().ok()) {
            s.enforce_build = Some(b);
        }
        if let Some(p) = vars.get("sv_pureLevel").and_then(|v| v.trim().parse().ok()) {
            s.pure_level = Some(p);
        }
        if let Some(o) = vars.get("onesync_enabled").and_then(|v| parse_bool(v)) {
            s.onesync = Some(o);
        }
        if let Some(b) = http_url(nonempty(vars.get("banner_detail")).or_else(|| nonempty(vars.get("banner_connecting")))) {
            s.banner_url = Some(b);
        }
        if let Some(i) = http_url(nonempty(vars.get("icon_url"))) {
            s.icon_url = Some(i);
        }
        if let Some(d) = ["discord_link", "Discord", "discord"].iter().find_map(|k| nonempty(vars.get(*k))) {
            s.discord = Some(d);
        }
        if let Some(p) = vars.get("peak_players").and_then(|v| v.trim().parse().ok()) {
            s.peak_players = Some(p);
        }
        if let Some(a) = vars.get("sv_appearAllowlisted").and_then(|v| parse_bool(v)) {
            s.allowlisted = a;
        }
    }

    /// Framework, anticheat, endpoint, country — everything derived from the raw fields.
    pub fn derive(&self, s: &mut Server) {
        let (fw, src) = self.rules.frameworks.detect(&s.resources, &s.tags);
        s.framework = fw;
        s.framework_source = src;
        s.anticheat = self.rules.frameworks.anticheat(&s.resources);
        if s.name_plain.is_empty() {
            s.name_plain = s.project_name.clone().unwrap_or_else(|| s.key.clone());
        }
        // Layer 1 (SYSTEM.md 2.1.3): what the API announced. Layer 2/3 (log / saved) is applied by the service.
        if s.endpoint.as_ref().is_none_or(|e| e.source == EndpointSource::Api) {
            s.endpoint = s.connect_endpoints.first().map(|a| classify(a, EndpointSource::Api, &self.rules.proxies, self.geo));
        }
        s.country = s
            .endpoint
            .as_ref()
            .and_then(|e| e.country.clone())
            .or_else(|| s.locale.as_deref().and_then(locale_region));
    }

    /// A server from the list stream.
    pub fn from_list(&self, raw: &pb::Server, now: i64) -> Server {
        let mut s = self.empty(&raw.end_point, now);
        if let Some(d) = &raw.data {
            s.name_raw = d.hostname.clone();
            s.name_plain = strip_codes(&d.hostname);
            s.clients = d.clients.max(0) as u32;
            s.max_clients = d.sv_maxclients.max(0) as u32;
            s.gametype = d.gametype.clone();
            s.mapname = d.mapname.clone();
            s.resources = d.resources.clone();
            s.server_version = (!d.server.is_empty()).then(|| d.server.clone());
            s.icon_version = (d.icon_version > 0).then_some(d.icon_version as u32);
            s.upvote_power = d.upvote_power.max(0) as u32;
            s.connect_endpoints = d.connect_end_points.clone();
            self.apply_vars(&mut s, &d.vars);
        }
        self.derive(&mut s);
        s
    }

    /// A server from `GET /api/servers/single/<key>` (`{ EndPoint, Data }`).
    pub fn from_single(&self, json: &Value, now: i64) -> Option<Server> {
        let key = json.get("EndPoint")?.as_str()?;
        let d = json.get("Data")?;
        let mut s = self.empty(key, now);
        s.name_raw = str_of(d, "hostname").unwrap_or_default();
        s.name_plain = strip_codes(&s.name_raw);
        s.clients = num_of(d, "clients").unwrap_or(0);
        s.max_clients = num_of(d, "sv_maxclients").or_else(|| num_of(d, "svMaxclients")).unwrap_or(0);
        s.gametype = str_of(d, "gametype").unwrap_or_default();
        s.mapname = str_of(d, "mapname").unwrap_or_default();
        s.resources = str_list(d, "resources");
        s.server_version = str_of(d, "server").filter(|v| !v.is_empty());
        s.icon_version = num_of(d, "iconVersion").filter(|v| *v > 0);
        s.upvote_power = num_of(d, "upvotePower").unwrap_or(0);
        s.connect_endpoints = str_list(d, "connectEndPoints");
        s.owner_name = str_of(d, "ownerName").filter(|v| !v.is_empty());
        if let Some(seen) = str_of(d, "lastSeen").and_then(|v| parse_iso(&v)) {
            s.last_seen = iso(seen);
        }
        let vars = vars_of(d);
        self.apply_vars(&mut s, &vars);
        if d.get("private").and_then(Value::as_bool) == Some(true) {
            s.allowlisted = true;
        }
        s.details_at = Some(now);
        self.derive(&mut s);
        Some(s)
    }

    /// Merges a server's own `info.json` (resources, vars, version).
    pub fn apply_info(&self, s: &mut Server, info: &Value, now: i64) {
        let res = str_list(info, "resources");
        if !res.is_empty() {
            s.resources = res;
        }
        if let Some(v) = str_of(info, "server").filter(|v| !v.is_empty()) {
            s.server_version = Some(v);
        }
        let vars = vars_of(info);
        self.apply_vars(s, &vars);
        s.details_at = Some(now);
        self.derive(s);
    }
}

/// `dynamic.json`: `{ clients: number, sv_maxclients: "string", hostname, … }` (findings §3).
pub fn parse_dynamic(v: &Value) -> Option<(u32, u32)> {
    let clients = num_of(v, "clients")?;
    let max = num_of(v, "sv_maxclients").unwrap_or(0);
    Some((clients, max))
}

/// Number that may be sent as a JSON number or a string.
pub fn num_of(v: &Value, key: &str) -> Option<u32> {
    match v.get(key)? {
        Value::Number(n) => n.as_u64().map(|x| x.min(u32::MAX as u64) as u32),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

pub fn str_of(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_string)
}

pub fn str_list(v: &Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default()
}

fn vars_of(v: &Value) -> HashMap<String, String> {
    v.get("vars")
        .and_then(Value::as_object)
        .map(|o| {
            o.iter()
                .map(|(k, v)| (k.clone(), v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use l911_core::events::EndpointKind;

    const SAMPLE: &[u8] = include_bytes!("../tests/fixtures/stream_sample.bin");

    fn enricher(rules: &Rules) -> Enricher<'_> {
        Enricher { rules, geo: None }
    }

    #[test]
    fn decodes_saved_real_stream_sample() {
        let (servers, stats) = decode_stream(SAMPLE);
        // 40 frames saved from the live stream: 32 gta5 (incl. 4 with clients = 0), 4 rdr3, 4 gta5enhanced.
        assert_eq!(stats.frames, 40);
        assert_eq!(stats.bad_frames, 0);
        assert_eq!(stats.other_games, 8);
        assert_eq!(servers.len(), 32);
        let rules = Rules::builtin();
        let e = enricher(&rules);
        let all: Vec<Server> = servers.iter().map(|s| e.from_list(s, 0)).collect();
        assert!(all.iter().all(|s| !s.key.is_empty() && s.key.len() <= 8));
        assert!(all.iter().all(|s| s.resources.is_empty()), "the list carries no resources (findings §1)");
        assert!(all.iter().all(|s| s.connect_endpoints.len() == 1));
        assert!(all.iter().any(|s| s.clients > 0 && s.max_clients >= s.clients));
        assert!(all.iter().any(|s| s.clients == 0), "proto3 omits clients = 0");
        assert!(all.iter().all(|s| s.enforce_build.is_none_or(|b| b > 1000)));
        assert!(all.iter().any(|s| !s.tags.is_empty()));
        assert!(all.iter().all(|s| !s.name_plain.contains('^')), "colour codes stripped");
        assert!(all.iter().any(|s| s.name_raw.contains('^')));
        let kinds: Vec<EndpointKind> = all.iter().filter_map(|s| s.endpoint.as_ref().map(|e| e.kind)).collect();
        assert!(kinds.contains(&EndpointKind::Direct));
        assert!(kinds.contains(&EndpointKind::Relay));
        assert!(kinds.contains(&EndpointKind::CdnProxy));
        // banners and icons are kept as announced URLs
        assert!(all.iter().any(|s| s.banner_url.is_some()));
    }

    #[test]
    fn frame_reader_rejects_bad_input() {
        let mut f = Frames::new(&[5, 0, 0, 0, 1, 2]);
        assert_eq!(f.next(), Some(Err(StreamError::Truncated(6))));
        let big = (70_000u32).to_le_bytes();
        assert_eq!(Frames::new(&big).next(), Some(Err(StreamError::FrameTooLarge(70_000))));
        // a truncated tail keeps what came before
        let mut bytes = SAMPLE.to_vec();
        bytes.extend_from_slice(&[9, 0, 0, 0, 1]);
        let (servers, stats) = decode_stream(&bytes);
        assert_eq!(servers.len(), 32);
        assert_eq!(stats.bad_frames, 1);
    }

    #[test]
    fn parses_single_server_json() {
        let json: Value = serde_json::from_str(include_str!("../tests/fixtures/single_sample.json")).unwrap();
        let rules = Rules::builtin();
        let s = enricher(&rules).from_single(&json, 1_000).unwrap();
        assert_eq!(s.key, "abc123x");
        assert_eq!(s.clients, 2);
        assert_eq!(s.max_clients, 2048);
        assert_eq!(s.enforce_build, Some(2944));
        assert_eq!(s.pure_level, Some(0));
        assert_eq!(s.onesync, Some(true));
        assert_eq!(s.discord.as_deref(), Some("https://discord.gg/example"));
        assert_eq!(s.owner_name.as_deref(), Some("owner_example"));
        assert_eq!(s.resources.len(), 9);
        assert_eq!(s.framework, Framework::Standalone);
        assert_eq!(s.framework_source, FrameworkSource::Resources);
        assert_eq!(s.details_at, Some(1_000));
        assert_eq!(s.endpoint.as_ref().unwrap().kind, EndpointKind::Direct);
        assert_eq!(s.locale.as_deref(), Some("pt-BR"));
        assert_eq!(s.country.as_deref(), Some("BR"), "no geo db in this test → locale region");
    }

    #[test]
    fn applies_info_and_dynamic() {
        let rules = Rules::builtin();
        let e = enricher(&rules);
        let (servers, _) = decode_stream(SAMPLE);
        let mut s = e.from_list(&servers[0], 0);
        let mut info: Value = serde_json::from_str(include_str!("../tests/fixtures/info_sample.json")).unwrap();
        info["resources"].as_array_mut().unwrap().push("es_extended".into());
        info["resources"].as_array_mut().unwrap().push("FiveGuard".into());
        e.apply_info(&mut s, &info, 5);
        assert_eq!(s.framework, Framework::Esx);
        assert_eq!(s.anticheat, vec!["FiveGuard"]);
        assert_eq!(s.pure_level, Some(0));
        assert_eq!(s.details_at, Some(5));
        let dynamic: Value = serde_json::from_str(include_str!("../tests/fixtures/dynamic_sample.json")).unwrap();
        assert_eq!(parse_dynamic(&dynamic), Some((31, 48)), "sv_maxclients arrives as a string");
    }
}
