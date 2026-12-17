//! Server model (SYSTEM.md 2.1 "نموذج السيرفر") and the shapes the commands return.

use l911_core::events::EndpointKind;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Detected server framework (rules/frameworks.json). `Unknown` = resources not fetched yet and no tag hint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
pub enum Framework {
    #[serde(rename = "QBCore")]
    QbCore,
    Qbox,
    #[serde(rename = "ESX")]
    Esx,
    #[serde(rename = "vRP")]
    Vrp,
    #[serde(rename = "ND")]
    Nd,
    Standalone,
    Unknown,
}

impl Framework {
    pub fn parse(id: &str) -> Option<Framework> {
        Some(match id {
            "QBCore" => Framework::QbCore,
            "Qbox" => Framework::Qbox,
            "ESX" => Framework::Esx,
            "vRP" => Framework::Vrp,
            "ND" => Framework::Nd,
            "Standalone" => Framework::Standalone,
            "Unknown" => Framework::Unknown,
            _ => return None,
        })
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Framework::QbCore => "QBCore",
            Framework::Qbox => "Qbox",
            Framework::Esx => "ESX",
            Framework::Vrp => "vRP",
            Framework::Nd => "ND",
            Framework::Standalone => "Standalone",
            Framework::Unknown => "Unknown",
        }
    }
}

/// How the framework was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum FrameworkSource {
    /// From the server's resource list (reliable).
    Resources,
    /// From the server's tags only (the list stream has no resources).
    Tags,
    None,
}

/// Where the shown address comes from (SYSTEM.md 2.1.3 layers).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum EndpointSource {
    /// `connectEndPoints` announced by the server list API.
    Api,
    /// The target this computer connected to (CitizenFX log / our own join).
    Log,
    /// Last address saved from an earlier connection.
    Saved,
}

/// Best known address of a server. Only what the API announced or what this client connected to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Endpoint {
    /// `ip:port`, `[ipv6]:port`, an announced URL, or `cfx.re/join/<code>`.
    pub address: String,
    pub kind: EndpointKind,
    /// ISO 3166 alpha-2 of the address (offline DB-IP Lite), when it is a plain IP.
    pub country: Option<String>,
    /// `AS13335`
    pub asn: Option<String>,
    pub asn_org: Option<String>,
    /// Relay / protection provider recognised from rules/proxies.json.
    pub provider: Option<String>,
    pub source: EndpointSource,
}

/// SYSTEM.md 2.1 server model (+ a few fields the API gives that the UI uses).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Server {
    /// cfx.re join code
    pub key: String,
    /// hostname with ^1 ^2 colour codes
    pub name_raw: String,
    pub name_plain: String,
    /// vars.sv_projectName (colour codes removed)
    pub project_name: Option<String>,
    /// vars.sv_projectDesc
    pub description: Option<String>,
    pub clients: u32,
    pub max_clients: u32,
    pub gametype: String,
    pub mapname: String,
    pub locale: Option<String>,
    /// Address country when known, else the locale's region.
    pub country: Option<String>,
    pub tags: Vec<String>,
    /// Empty until details were fetched (the list stream carries none).
    pub resources: Vec<String>,
    pub server_version: Option<String>,
    /// vars.sv_enforceGameBuild
    pub enforce_build: Option<u32>,
    /// vars.sv_pureLevel (details only)
    pub pure_level: Option<u8>,
    pub onesync: Option<bool>,
    pub framework: Framework,
    pub framework_source: FrameworkSource,
    pub anticheat: Vec<String>,
    /// vars.banner_detail / banner_connecting
    pub banner_url: Option<String>,
    pub icon_version: Option<u32>,
    /// vars.icon_url
    pub icon_url: Option<String>,
    pub discord: Option<String>,
    pub connect_endpoints: Vec<String>,
    pub endpoint: Option<Endpoint>,
    pub owner_name: Option<String>,
    pub upvote_power: u32,
    pub peak_players: Option<u32>,
    /// vars.sv_appearAllowlisted / private
    pub allowlisted: bool,
    /// ISO-8601
    pub last_seen: String,
    /// Unix ms of the last details fetch (single API / info.json); `None` = list data only.
    pub details_at: Option<i64>,
}

/// One list row: what the grid and the compact list need, nothing more.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ServerRow {
    pub key: String,
    pub name_plain: String,
    pub project_name: Option<String>,
    pub description: Option<String>,
    pub clients: u32,
    pub max_clients: u32,
    pub locale: Option<String>,
    pub country: Option<String>,
    pub tags: Vec<String>,
    pub framework: Framework,
    pub framework_source: FrameworkSource,
    pub banner_url: Option<String>,
    pub icon_url: Option<String>,
    pub endpoint_kind: Option<EndpointKind>,
    pub enforce_build: Option<u32>,
    pub upvote_power: u32,
    pub allowlisted: bool,
    pub favorite: bool,
    pub ping_ms: Option<u32>,
    pub color: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum SortKey {
    #[default]
    Relevance,
    Players,
    Name,
    Upvotes,
    Ping,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct ListFilters {
    /// ISO alpha-2, any of
    pub countries: Vec<String>,
    /// locale language prefix (`ar`, `en`, `pt`…), any of
    pub languages: Vec<String>,
    pub frameworks: Vec<Framework>,
    /// all of (case-insensitive)
    pub tags: Vec<String>,
    pub endpoint_kinds: Vec<EndpointKind>,
    pub min_players: u32,
    pub hide_full: bool,
    pub hide_empty: bool,
    pub hide_allowlisted: bool,
    pub favorites_only: bool,
    pub build: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct PageReq {
    pub offset: u32,
    pub limit: u32,
}

impl Default for PageReq {
    fn default() -> Self {
        PageReq { offset: 0, limit: 60 }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ListResult {
    pub total: u32,
    pub rows: Vec<ServerRow>,
    /// Search + filter + sort time on the whole list.
    pub took_ms: f64,
    /// Unix ms the list was fetched (cache or network); `None` = no list yet.
    pub list_at: Option<i64>,
    pub refreshing: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct FacetCount {
    pub value: String,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Facets {
    pub total: u32,
    pub players_online: u32,
    pub countries: Vec<FacetCount>,
    pub languages: Vec<FacetCount>,
    pub tags: Vec<FacetCount>,
    pub frameworks: Vec<FacetCount>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct KnownEndpoint {
    pub endpoint: String,
    /// `api` | `log`
    pub source: String,
    pub first_seen: i64,
    pub last_seen: i64,
}

/// Full view of one server (`get`, `summaries`). Superset of the UI's `ServerSummary`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ServerView {
    pub server: Server,
    pub color: String,
    pub ping_ms: Option<u32>,
    pub favorite: bool,
    pub profile_id: Option<String>,
    pub known_endpoints: Vec<KnownEndpoint>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum LiveSource {
    /// The server's own dynamic.json
    Dynamic,
    /// The list API
    Api,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct LiveInfo {
    pub key: String,
    pub clients: u32,
    pub max_clients: u32,
    pub ping_ms: Option<u32>,
    pub source: LiveSource,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PlayerInfo {
    pub id: u32,
    pub name: String,
    pub ping: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ResourceGroupKind {
    Framework,
    Anticheat,
    Voice,
    Database,
    Admin,
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ResourceGroup {
    pub kind: ResourceGroupKind,
    pub names: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ResourcesView {
    pub total: u32,
    pub framework: Framework,
    pub anticheat: Vec<String>,
    pub groups: Vec<ResourceGroup>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum HistoryRange {
    Day,
    Week,
    Month,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Sample {
    pub at: i64,
    pub clients: u32,
    pub ping_ms: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct HistoryView {
    pub samples: Vec<Sample>,
    /// 7 × 24 average players by local weekday (0 = Monday) and hour; `None` = no sample yet.
    pub peak: Vec<Option<f32>>,
    /// Index into `peak` of the busiest hour, if any.
    pub peak_slot: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ServerChange {
    pub key: String,
    pub at: i64,
    /// `enforce_build` | `pure_level` | `server_version` | `resources` | `endpoint`
    pub field: String,
    pub old: Option<String>,
    pub new: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct FavoriteView {
    pub server_key: String,
    pub position: u32,
    pub profile_id: Option<String>,
    /// ISO-8601
    pub added_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum QueueState {
    Waiting,
    Joining,
    Joined,
    TimedOut,
    Cancelled,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct QueueStatus {
    pub key: String,
    pub state: QueueState,
    pub started_at: i64,
    pub clients: Option<u32>,
    pub max_clients: Option<u32>,
    pub checks: u32,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct CompareRow {
    pub field: String,
    pub a: Option<String>,
    pub b: Option<String>,
    pub same: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct CompareView {
    pub a: ServerView,
    pub b: ServerView,
    pub rows: Vec<CompareRow>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct RefreshReport {
    pub count: u32,
    pub took_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ServersStatus {
    pub count: u32,
    pub list_at: Option<i64>,
    pub refreshing: bool,
    pub last_error: Option<String>,
    /// e.g. `dbip-lite 2026-12`
    pub geo_edition: Option<String>,
    /// Unix ms until which API calls are paused after a 429.
    pub api_paused_until: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionState {
    Connecting,
    Connected,
}

/// What the CitizenFX log says the client is doing right now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ConnectionInfo {
    pub state: ConnectionState,
    pub endpoint: Option<String>,
    pub endpoint_kind: Option<EndpointKind>,
    pub server_key: Option<String>,
    pub server_name: Option<String>,
    pub build: Option<u32>,
    pub onesync: Option<bool>,
    pub since: i64,
    /// Latest TCP ping to the connected endpoint (every 10 s while connected), ms.
    pub ping_ms: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionSource {
    /// Recorded while the launcher was running.
    Live,
    /// Imported from a CitizenFX log FiveM wrote (also stays from before the launcher existed).
    Log,
}

/// One stay on a server (`connections(since, until)`), oldest first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ConnectionRecord {
    /// Stable row id; consumers use it to import idempotently.
    pub id: i64,
    pub connected_at: i64,
    /// `None` only for the connection that is live right now. A stay the launcher lost track of
    /// (killed while connected) ends at its last heartbeat with reason `lost`.
    pub disconnected_at: Option<i64>,
    /// `game_exited`, `reconnect`, `log_end`, `lost` or the client's own disconnect text.
    pub reason: Option<String>,
    /// Address the client used, or `cfx.re/join/<code>`; `None` for a browser join the log does not name.
    pub endpoint: Option<String>,
    pub endpoint_kind: Option<EndpointKind>,
    pub server_key: Option<String>,
    pub server_name: Option<String>,
    pub build: Option<u32>,
    pub source: ConnectionSource,
}

/// Result of importing the CitizenFX logs into the connection history.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct LogImportReport {
    /// Log files read this time (files imported before are skipped).
    pub files: u32,
    pub added: u32,
    /// Stays already covered by a stored row (recorded live, or an earlier import).
    pub skipped: u32,
}
