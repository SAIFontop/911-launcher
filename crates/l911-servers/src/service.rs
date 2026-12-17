//! The servers section at runtime: list + cache, details, favorites, history, change detection,
//! auto-queue, CitizenFX log → `ServerConnected` / `ServerDisconnected`, connection history and
//! the live ping to the connected server (`core.ping`), preflight step 20.

use crate::api::{Api, ApiError, SINGLE_TTL};
use crate::changes;
use crate::classify::{classify, Address};
use crate::connections::{connections_from_log, log_file_start_ms};
use crate::db::{Db, DbError, NewConnection, DAY_MS};
use crate::geo::Geo;
use crate::history::{local_slot, peak_grid};
use crate::index::{Index, SearchCtx};
use crate::logs::{parse_line, ConnEvent, LogTailer, Session};
use crate::model::*;
use crate::ping::{tcp_ping, tcp_ping_n};
use crate::rules::Rules;
use crate::stream::{decode_stream, num_of, parse_dynamic, str_of, Enricher};
use crate::text::color_for;
use l911_core::events::{CoreEvent, EndpointKind, NotifyLevel};
use l911_core::preflight::{order, PreflightReport, ServerHint};
use l911_core::{async_trait, Core, ErrorPayload, PreflightCtx, PreflightStep, StepOutcome};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::Duration;

/// Section-local UI events (`app.emit`).
pub const EV_UPDATED: &str = "servers://updated";
pub const EV_FAVORITES: &str = "servers://favorites";
pub const EV_QUEUE: &str = "servers://queue";
pub const EV_CONNECTION: &str = "servers://connection";

pub const LIST_REFRESH: Duration = Duration::from_secs(10 * 60);
pub const FAVORITES_REFRESH: Duration = Duration::from_secs(60);
pub const SAMPLE_EVERY: Duration = Duration::from_secs(5 * 60);
pub const LOG_POLL: Duration = Duration::from_secs(1);
pub const QUEUE_POLL: Duration = Duration::from_secs(5);
pub const QUEUE_LIMIT: Duration = Duration::from_secs(30 * 60);
/// While connected: one ping (2 TCP connects) to the connected endpoint this often.
pub const LIVE_PING_EVERY: Duration = Duration::from_secs(10);
/// While connected: the connection row's heartbeat is written this often.
pub const CONN_HEARTBEAT: Duration = Duration::from_secs(30);
/// Log files larger than this are not imported (a normal session log is well under 1 MB).
pub const MAX_IMPORT_LOG: u64 = 64 * 1024 * 1024;
/// Preflight step 2: server status within 3 s.
pub const STATUS_TIMEOUT: Duration = Duration::from_secs(3);

pub type Emitter = Arc<dyn Fn(&'static str, Value) + Send + Sync>;

impl From<DbError> for ErrorPayload {
    fn from(e: DbError) -> Self {
        ErrorPayload::new("servers.db", Some(e.to_string()))
    }
}

fn err(code: &str, detail: impl Into<String>) -> ErrorPayload {
    ErrorPayload::new(code, Some(detail.into()))
}

struct QueueRun {
    status: QueueStatus,
    cancel: tokio::sync::watch::Sender<bool>,
}

pub struct Servers {
    pub core: Arc<Core>,
    api: Api,
    rules: Rules,
    db: Mutex<Db>,
    index: RwLock<Index>,
    /// Servers stored in servers.db (favorites, opened, joined): details survive list refreshes.
    stored: Mutex<HashMap<String, Server>>,
    favorites: RwLock<HashSet<String>>,
    /// Last address this client connected to, per server (layer 3).
    log_endpoints: Mutex<HashMap<String, String>>,
    pings: Mutex<HashMap<String, u32>>,
    geo: OnceLock<Option<Geo>>,
    geo_dir: PathBuf,
    cache_file: PathBuf,
    refreshing: AtomicBool,
    /// Set by the first UI request; the first network refresh waits for it (no traffic from
    /// app tests or a launcher that never shows server data).
    ui_seen: AtomicBool,
    ui_wake: tokio::sync::Notify,
    last_error: Mutex<Option<String>>,
    queue: Mutex<Option<QueueRun>>,
    connection: Mutex<Option<ConnectionInfo>>,
    /// `connections` row of the live connection.
    conn_row: Mutex<Option<i64>>,
    last_join: Mutex<Option<(String, i64)>>,
    emit: Emitter,
}

impl Servers {
    /// `api_base`: [`crate::api::API_BASE`] in the app; tests pass an unroutable address.
    pub fn new(core: Arc<Core>, api_base: &str, emit: Emitter) -> Result<Arc<Servers>, ErrorPayload> {
        let db = Db::open(&core.dirs.db_file("servers"))?;
        let stored = db.load_servers()?;
        let favorites: HashSet<String> = db.favorites()?.into_iter().map(|f| f.server_key).collect();
        let mut log_endpoints = HashMap::new();
        for key in stored.keys() {
            if let Some(e) = db.last_log_endpoint(key)? {
                log_endpoints.insert(key.clone(), e);
            }
        }
        let rules = Rules::load(&core.dirs.root.join("rules"));
        let api = Api::new(api_base)?;
        Ok(Arc::new(Servers {
            geo_dir: core.dirs.cache.join("geo"),
            cache_file: core.dirs.cache.join("servers.bin"),
            core,
            api,
            rules,
            db: Mutex::new(db),
            index: RwLock::new(Index::default()),
            stored: Mutex::new(stored),
            favorites: RwLock::new(favorites),
            log_endpoints: Mutex::new(log_endpoints),
            pings: Mutex::new(HashMap::new()),
            geo: OnceLock::new(),
            refreshing: AtomicBool::new(false),
            ui_seen: AtomicBool::new(false),
            ui_wake: tokio::sync::Notify::new(),
            last_error: Mutex::new(None),
            queue: Mutex::new(None),
            connection: Mutex::new(None),
            conn_row: Mutex::new(None),
            last_join: Mutex::new(None),
            emit,
        }))
    }

    fn geo(&self) -> Option<&Geo> {
        self.geo
            .get_or_init(|| match Geo::open(&self.geo_dir) {
                Ok(g) => Some(g),
                Err(e) => {
                    tracing::warn!(%e, "geo database unavailable");
                    None
                }
            })
            .as_ref()
    }

    fn enricher(&self) -> Enricher<'_> {
        Enricher { rules: &self.rules, geo: self.geo() }
    }

    fn favorite_set(&self) -> HashSet<String> {
        self.favorites.read().unwrap().clone()
    }

    // ---------- list ----------

    /// Merges stored details and the endpoint layers 2/3 into a server built from list data.
    fn complete(&self, mut s: Server, stored: Option<&Server>, e: &Enricher) -> Server {
        if let Some(d) = stored.filter(|d| d.details_at.is_some()) {
            s.resources = d.resources.clone();
            s.pure_level = d.pure_level;
            s.onesync = d.onesync.or(s.onesync);
            s.discord = d.discord.clone().or(s.discord);
            s.owner_name = d.owner_name.clone();
            s.details_at = d.details_at;
            s.anticheat = d.anticheat.clone();
            e.derive(&mut s);
        }
        self.apply_endpoint_layers(&mut s, e);
        s
    }

    /// SYSTEM.md 2.1.3: an explicit `IP:PORT` from the API wins; otherwise the address this client
    /// connected to (log) or the last saved one. Never anything else.
    fn apply_endpoint_layers(&self, s: &mut Server, e: &Enricher) {
        let api_is_ip = s.endpoint.as_ref().is_some_and(|ep| matches!(Address::parse(&ep.address), Some(Address::Ip(..))));
        if api_is_ip {
            return;
        }
        let Some(addr) = self.log_endpoints.lock().unwrap().get(&s.key).cloned() else { return };
        if !matches!(Address::parse(&addr), Some(Address::Ip(..))) {
            return;
        }
        let live = self.connection.lock().unwrap().as_ref().is_some_and(|c| c.server_key.as_deref() == Some(&s.key));
        let source = if live { EndpointSource::Log } else { EndpointSource::Saved };
        s.endpoint = Some(classify(&addr, source, &self.rules.proxies, e.geo));
        if let Some(c) = s.endpoint.as_ref().and_then(|ep| ep.country.clone()) {
            s.country = Some(c);
        }
    }

    /// Builds the index from a raw stream body (blocking work).
    pub fn build_index(&self, bytes: &[u8], list_at: i64) -> Index {
        let (raw, stats) = decode_stream(bytes);
        let e = self.enricher();
        let stored = self.stored.lock().unwrap().clone();
        let servers: Vec<Server> = raw.iter().map(|r| self.complete(e.from_list(r, list_at), stored.get(&r.end_point), &e)).collect();
        tracing::info!(frames = stats.frames, kept = stats.kept, other = stats.other_games, bad = stats.bad_frames, "server list decoded");
        Index::new(servers, Some(list_at))
    }

    /// Instant list at start from `cache/servers.bin` (gzip of the last stream body).
    pub fn load_cache(&self) -> Option<i64> {
        let gz = std::fs::read(&self.cache_file).ok()?;
        let at = std::fs::metadata(&self.cache_file).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as i64;
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&gz[..]), &mut bytes).ok()?;
        let idx = self.build_index(&bytes, at);
        if idx.is_empty() {
            return None;
        }
        let n = idx.len();
        *self.index.write().unwrap() = idx;
        (self.emit)(EV_UPDATED, json!({ "count": n, "list_at": at, "source": "cache" }));
        Some(at)
    }

    fn save_cache(&self, bytes: &[u8]) {
        let mut enc = flate2::write::GzEncoder::new(Vec::with_capacity(bytes.len() / 3), flate2::Compression::fast());
        let gz = std::io::Write::write_all(&mut enc, bytes).and_then(|_| enc.finish());
        match gz {
            Ok(gz) => {
                if let Err(e) = l911_core::fsutil::write_atomic(&self.cache_file, &gz) {
                    tracing::warn!(%e, "could not write server list cache");
                }
            }
            Err(e) => tracing::warn!(%e, "could not compress server list cache"),
        }
    }

    /// Downloads the full list and swaps the index (SYSTEM.md 2.1: on demand + every 10 min).
    pub async fn refresh_list(self: &Arc<Self>) -> Result<RefreshReport, ErrorPayload> {
        if self.refreshing.swap(true, Ordering::SeqCst) {
            return Err(err("servers.busy", "a refresh is already running"));
        }
        let started = std::time::Instant::now();
        let result = async {
            let bytes = self.api.stream().await?;
            let me = self.clone();
            let n = tokio::task::spawn_blocking(move || {
                let now = l911_core::now_ms();
                let idx = me.build_index(&bytes, now);
                let n = idx.len();
                if n > 0 {
                    *me.index.write().unwrap() = idx;
                    me.save_cache(&bytes);
                }
                (n, now)
            })
            .await
            .map_err(|e| err("servers.internal", e.to_string()))?;
            Ok::<_, ErrorPayload>(n)
        }
        .await;
        self.refreshing.store(false, Ordering::SeqCst);
        match result {
            Ok((0, _)) => Err(err("servers.invalid_response", "empty server list")),
            Ok((n, at)) => {
                *self.last_error.lock().unwrap() = None;
                (self.emit)(EV_UPDATED, json!({ "count": n, "list_at": at, "source": "network" }));
                Ok(RefreshReport { count: n as u32, took_ms: started.elapsed().as_secs_f64() * 1000.0 })
            }
            Err(e) => {
                *self.last_error.lock().unwrap() = Some(e.code.clone());
                Err(e)
            }
        }
    }

    pub fn list(&self, query: &str, filters: &ListFilters, sort: SortKey, page: PageReq) -> ListResult {
        let favs = self.favorite_set();
        let pings = self.pings.lock().unwrap().clone();
        let ctx = SearchCtx { favorites: Some(&favs), pings: Some(&pings) };
        let mut r = self.index.read().unwrap().search(query, filters, sort, page, &ctx);
        r.refreshing = self.refreshing.load(Ordering::SeqCst);
        r
    }

    pub fn facets(&self) -> Facets {
        self.index.read().unwrap().facets()
    }

    pub fn status(&self) -> ServersStatus {
        let idx = self.index.read().unwrap();
        ServersStatus {
            count: idx.len() as u32,
            list_at: idx.list_at,
            refreshing: self.refreshing.load(Ordering::SeqCst),
            last_error: self.last_error.lock().unwrap().clone(),
            geo_edition: self.geo.get().and_then(|g| g.as_ref()).map(|g| format!("dbip-lite {}", g.edition)),
            api_paused_until: self.api.paused_until(),
        }
    }

    // ---------- one server ----------

    /// Freshest known copy: stored details if newer than the list, else the list entry.
    pub fn current(&self, key: &str) -> Option<Server> {
        let listed = self.index.read().unwrap().get(key).cloned();
        let stored = self.stored.lock().unwrap().get(key).cloned();
        match (listed, stored) {
            (Some(l), Some(s)) => {
                let list_at = self.index.read().unwrap().list_at.unwrap_or(0);
                if s.details_at.unwrap_or(0) >= list_at {
                    Some(s)
                } else {
                    Some(l)
                }
            }
            (l, s) => l.or(s),
        }
    }

    pub fn view(&self, s: Server) -> Result<ServerView, ErrorPayload> {
        let db = self.db.lock().unwrap();
        Ok(ServerView {
            color: color_for(&s.key),
            ping_ms: self.pings.lock().unwrap().get(&s.key).copied(),
            favorite: self.favorites.read().unwrap().contains(&s.key),
            profile_id: db.favorite_profile(&s.key)?,
            known_endpoints: db.known_endpoints(&s.key)?,
            server: s,
        })
    }

    /// Stores a detailed snapshot: change detection, `server_changes`, notification for favorites.
    fn store(&self, s: &Server) -> Result<Vec<ServerChange>, ErrorPayload> {
        let now = l911_core::now_ms();
        let prev = self.stored.lock().unwrap().get(&s.key).cloned();
        let changes = prev.as_ref().map(|p| changes::detect(p, s, now)).unwrap_or_default();
        {
            let mut db = self.db.lock().unwrap();
            db.upsert_server(s, now)?;
            if !changes.is_empty() {
                db.add_changes(&changes)?;
            }
            for e in &s.connect_endpoints {
                db.touch_endpoint(&s.key, e, "api", now)?;
            }
        }
        self.stored.lock().unwrap().insert(s.key.clone(), s.clone());
        if !changes.is_empty() && self.favorites.read().unwrap().contains(&s.key) {
            let name = s.project_name.clone().unwrap_or_else(|| s.name_plain.clone());
            let detail = json!({
                "key": s.key,
                "name": name,
                "changes": changes.iter().map(|c| json!({ "field": c.field, "old": c.old, "new": c.new })).collect::<Vec<_>>(),
            });
            self.core.events.notify(NotifyLevel::Info, "server_change", detail.to_string());
        }
        Ok(changes)
    }

    /// Single API → details (+ the server's own info.json when it is reachable directly).
    pub async fn fetch_details(&self, key: &str, max_age: Duration) -> Result<Server, ErrorPayload> {
        let json = self.api.single(key, max_age).await?;
        let e = self.enricher();
        let s = e.from_single(&json, l911_core::now_ms()).ok_or_else(|| err("servers.invalid_response", "single"))?;
        let stored = self.stored.lock().unwrap().get(key).cloned();
        let mut s = self.complete(s, None, &e);
        if s.resources.is_empty() {
            if let Some(old) = stored.filter(|o| !o.resources.is_empty()) {
                s.resources = old.resources;
                e.derive(&mut s);
                self.apply_endpoint_layers(&mut s, &e);
            }
        }
        self.store(&s)?;
        Ok(s)
    }

    /// Details (single API, cached 60 s) and a TCP ping to the announced address, in parallel.
    pub async fn get(&self, key: &str) -> Result<ServerView, ErrorPayload> {
        let listed = self.current(key);
        let ping = async {
            match &listed {
                Some(s) => self.ping(s).await,
                None => None,
            }
        };
        let (details, _) = tokio::join!(self.fetch_details(key, SINGLE_TTL), ping);
        let s = match details {
            Ok(s) => s,
            Err(e) => match self.current(key) {
                Some(s) => {
                    tracing::debug!(key, code = %e.code, "details unavailable, using list data");
                    s
                }
                None => return Err(e),
            },
        };
        self.view(s)
    }

    /// Views for the Play screen (favorites + selected); no network.
    pub fn summaries(&self, keys: &[String]) -> Result<Vec<ServerView>, ErrorPayload> {
        keys.iter().filter_map(|k| self.current(k)).map(|s| self.view(s)).collect()
    }

    fn http_base(s: &Server) -> Option<String> {
        let addr = s.endpoint.as_ref().map(|e| e.address.as_str()).or(s.connect_endpoints.first().map(String::as_str))?;
        let parsed = Address::parse(addr)?;
        // cfx.re relays are not queried directly; the API answers for them.
        if let Address::Url { host, .. } = &parsed {
            if crate::rules::ProxyRules::host_matches(host, "cfx.re") {
                return None;
            }
        }
        parsed.http_base()
    }

    fn ping_target(s: &Server) -> Option<(String, u16)> {
        let addr = s.endpoint.as_ref().map(|e| e.address.as_str()).or(s.connect_endpoints.first().map(String::as_str))?;
        Address::parse(addr)?.tcp_target()
    }

    pub async fn ping(&self, s: &Server) -> Option<u32> {
        let (host, port) = Self::ping_target(s)?;
        let ms = tcp_ping(&host, port).await;
        if let Some(ms) = ms {
            self.pings.lock().unwrap().insert(s.key.clone(), ms);
        }
        ms
    }

    /// `dynamic.json` (direct servers) or the API, plus a TCP ping.
    pub async fn live(&self, key: &str) -> Result<LiveInfo, ErrorPayload> {
        let s = self.current(key).ok_or_else(|| err("servers.unknown_server", key))?;
        let dynamic = async {
            let base = Self::http_base(&s)?;
            let v = self.api.server_json(&base, "dynamic.json", STATUS_TIMEOUT).await.ok()?;
            parse_dynamic(&v)
        };
        let (dynamic, ping) = tokio::join!(dynamic, self.ping(&s));
        let at = l911_core::now_ms();
        if let Some((clients, max)) = dynamic {
            return Ok(LiveInfo { key: key.into(), clients, max_clients: if max > 0 { max } else { s.max_clients }, ping_ms: ping, source: LiveSource::Dynamic, at });
        }
        let d = self.fetch_details(key, SINGLE_TTL).await.unwrap_or(s);
        Ok(LiveInfo { key: key.into(), clients: d.clients, max_clients: d.max_clients, ping_ms: ping, source: LiveSource::Api, at })
    }

    /// Players of one server. Names are passed through, never stored.
    pub async fn players(&self, key: &str) -> Result<Vec<PlayerInfo>, ErrorPayload> {
        let s = self.current(key).ok_or_else(|| err("servers.unknown_server", key))?;
        let mut list: Option<Value> = None;
        if let Some(base) = Self::http_base(&s) {
            list = self.api.server_json(&base, "players.json", Duration::from_secs(5)).await.ok();
        }
        if list.as_ref().is_none_or(|v| v.as_array().is_none_or(|a| a.is_empty())) {
            let single = self.api.single(key, SINGLE_TTL).await?;
            list = single.get("Data").and_then(|d| d.get("players")).cloned();
        }
        let Some(Value::Array(items)) = list else {
            return Err(err("servers.players_hidden", key));
        };
        players_from(&items, s.clients).ok_or_else(|| err("servers.players_hidden", key))
    }

    pub async fn resources(&self, key: &str) -> Result<ResourcesView, ErrorPayload> {
        let mut s = self.current(key).ok_or_else(|| err("servers.unknown_server", key))?;
        if s.resources.is_empty() {
            s = self.fetch_details(key, SINGLE_TTL).await?;
        }
        if s.resources.is_empty() {
            if let Some(base) = Self::http_base(&s) {
                if let Ok(info) = self.api.server_json(&base, "info.json", STATUS_TIMEOUT).await {
                    self.enricher().apply_info(&mut s, &info, l911_core::now_ms());
                    self.store(&s)?;
                }
            }
        }
        Ok(crate::resources::group(&self.rules.frameworks, &s))
    }

    pub fn history(&self, key: &str, range: HistoryRange) -> Result<HistoryView, ErrorPayload> {
        let now = l911_core::now_ms();
        let since = now
            - match range {
                HistoryRange::Day => DAY_MS,
                HistoryRange::Week => 7 * DAY_MS,
                HistoryRange::Month => 30 * DAY_MS,
            };
        let db = self.db.lock().unwrap();
        let all = db.samples(key, now - crate::db::MAX_KEEP_MS)?;
        let (peak, peak_slot) = peak_grid(&all, local_slot);
        Ok(HistoryView { samples: all.into_iter().filter(|s| s.at >= since).collect(), peak, peak_slot })
    }

    pub fn changes(&self, key: &str) -> Result<Vec<ServerChange>, ErrorPayload> {
        Ok(self.db.lock().unwrap().changes(key, 100)?)
    }

    pub async fn compare(&self, a: &str, b: &str) -> Result<CompareView, ErrorPayload> {
        let (va, vb) = tokio::join!(self.get(a), self.get(b));
        let (va, vb) = (va?, vb?);
        Ok(crate::resources::compare(va, vb))
    }

    // ---------- favorites ----------

    pub fn favorites(&self) -> Result<Vec<FavoriteView>, ErrorPayload> {
        Ok(self.db.lock().unwrap().favorites()?)
    }

    fn favorites_changed(&self) -> Result<Vec<FavoriteView>, ErrorPayload> {
        let favs = self.favorites()?;
        *self.favorites.write().unwrap() = favs.iter().map(|f| f.server_key.clone()).collect();
        (self.emit)(EV_FAVORITES, json!({ "count": favs.len() }));
        Ok(favs)
    }

    pub async fn favorite_add(self: &Arc<Self>, key: &str) -> Result<Vec<FavoriteView>, ErrorPayload> {
        let s = self.current(key).ok_or_else(|| err("servers.unknown_server", key))?;
        {
            let db = self.db.lock().unwrap();
            db.favorite_add(key, l911_core::now_ms())?;
        }
        if !self.stored.lock().unwrap().contains_key(key) {
            self.store(&s)?;
        }
        let favs = self.favorites_changed()?;
        // Details (resources, framework) in the background.
        let me = self.clone();
        let key = key.to_string();
        tauri::async_runtime::spawn(async move {
            let _ = me.fetch_details(&key, SINGLE_TTL).await;
            (me.emit)(EV_FAVORITES, json!({ "key": key }));
        });
        Ok(favs)
    }

    pub fn favorite_remove(&self, key: &str) -> Result<Vec<FavoriteView>, ErrorPayload> {
        self.db.lock().unwrap().favorite_remove(key)?;
        self.favorites_changed()
    }

    pub fn favorite_reorder(&self, keys: &[String]) -> Result<Vec<FavoriteView>, ErrorPayload> {
        self.db.lock().unwrap().favorite_reorder(keys)?;
        self.favorites_changed()
    }

    pub fn favorite_set_profile(&self, key: &str, profile_id: Option<&str>) -> Result<Vec<FavoriteView>, ErrorPayload> {
        self.db.lock().unwrap().favorite_set_profile(key, profile_id)?;
        self.favorites_changed()
    }

    /// Every minute: favorites' details (single API, ≤ 4 in parallel through the limiter).
    async fn refresh_favorites(&self) {
        let keys: Vec<String> = self.favorite_set().into_iter().collect();
        let futs = keys.iter().map(|k| self.fetch_details(k, SINGLE_TTL));
        for (k, r) in keys.iter().zip(futures::future::join_all(futs).await) {
            if let Err(e) = r {
                tracing::debug!(key = %k, code = %e.code, "favorite refresh failed");
            }
        }
        if !keys.is_empty() {
            (self.emit)(EV_FAVORITES, json!({ "refreshed": keys.len() }));
        }
    }

    /// Every 5 minutes: one sample (players, ping) per favorite.
    async fn sample_favorites(&self) {
        let now = l911_core::now_ms();
        for key in self.favorite_set() {
            let Some(s) = self.current(&key) else { continue };
            let ping = self.ping(&s).await;
            if let Err(e) = self.db.lock().unwrap().add_sample(&key, now, s.clients, ping) {
                tracing::warn!(%e, "sample not saved");
            }
        }
    }

    // ---------- join + queue ----------

    /// Target for `fivem://connect/`: the announced `ip:port` when the server is direct, else its cfx.re code.
    pub fn join_target(&self, key: &str) -> Result<String, ErrorPayload> {
        let s = self.current(key).ok_or_else(|| err("servers.unknown_server", key))?;
        let direct = s
            .endpoint
            .as_ref()
            .filter(|e| e.source == EndpointSource::Api && matches!(e.kind, EndpointKind::Direct | EndpointKind::Private))
            .and_then(|e| Address::parse(&e.address))
            .filter(|a| matches!(a, Address::Ip(..)))
            .and_then(|a| a.join_target());
        Ok(direct.unwrap_or_else(|| format!("cfx.re/join/{}", s.key)))
    }

    /// PLAY: core preflight (with our step 20) then `fivem://connect/…`.
    pub async fn join(&self, key: &str, allow_running: bool) -> Result<PreflightReport, ErrorPayload> {
        let target = self.join_target(key)?;
        if let Some(s) = self.current(key) {
            if !self.stored.lock().unwrap().contains_key(key) {
                self.store(&s)?;
            }
        }
        self.core.join(&target, allow_running).await
    }

    pub fn queue_status(&self) -> Option<QueueStatus> {
        self.queue.lock().unwrap().as_ref().map(|q| q.status.clone())
    }

    fn set_queue(&self, f: impl FnOnce(&mut QueueStatus)) -> Option<QueueStatus> {
        let mut q = self.queue.lock().unwrap();
        let run = q.as_mut()?;
        f(&mut run.status);
        let st = run.status.clone();
        drop(q);
        (self.emit)(EV_QUEUE, serde_json::to_value(&st).unwrap_or_default());
        Some(st)
    }

    /// Auto-queue (SYSTEM.md 2.1 "الطابور التلقائي"): checks every 5 s, joins on a free slot,
    /// gives up after 30 minutes.
    pub fn queue_start(self: &Arc<Self>, key: &str) -> Result<QueueStatus, ErrorPayload> {
        let s = self.current(key).ok_or_else(|| err("servers.unknown_server", key))?;
        self.queue_cancel();
        let (tx, mut rx) = tokio::sync::watch::channel(false);
        let status = QueueStatus {
            key: key.to_string(),
            state: QueueState::Waiting,
            started_at: l911_core::now_ms(),
            clients: Some(s.clients),
            max_clients: Some(s.max_clients),
            checks: 0,
            detail: None,
        };
        *self.queue.lock().unwrap() = Some(QueueRun { status: status.clone(), cancel: tx });
        (self.emit)(EV_QUEUE, serde_json::to_value(&status).unwrap_or_default());
        let me = self.clone();
        let key = key.to_string();
        tauri::async_runtime::spawn(async move {
            let deadline = tokio::time::Instant::now() + QUEUE_LIMIT;
            loop {
                let live = me.live(&key).await;
                if *rx.borrow() {
                    return;
                }
                if let Ok(l) = &live {
                    me.set_queue(|q| {
                        q.checks += 1;
                        q.clients = Some(l.clients);
                        q.max_clients = Some(l.max_clients);
                    });
                    if l.max_clients > 0 && l.clients < l.max_clients {
                        me.set_queue(|q| q.state = QueueState::Joining);
                        let r = me.join(&key, false).await;
                        me.set_queue(|q| match r {
                            Ok(rep) if rep.ok => q.state = QueueState::Joined,
                            Ok(rep) => {
                                q.state = QueueState::Failed;
                                q.detail = rep.error.map(|e| e.code);
                            }
                            Err(e) => {
                                q.state = QueueState::Failed;
                                q.detail = Some(e.code);
                            }
                        });
                        if let Some(st) = me.queue_status() {
                            me.core.events.notify(NotifyLevel::Info, "slot_free", json!({ "key": key, "state": st.state }).to_string());
                        }
                        return;
                    }
                }
                tokio::select! {
                    _ = tokio::time::sleep_until(deadline) => {
                        me.set_queue(|q| q.state = QueueState::TimedOut);
                        return;
                    }
                    _ = tokio::time::sleep(QUEUE_POLL) => {}
                    _ = rx.changed() => return,
                }
            }
        });
        Ok(status)
    }

    pub fn queue_cancel(&self) -> Option<QueueStatus> {
        let st = self.set_queue(|q| {
            if q.state == QueueState::Waiting {
                q.state = QueueState::Cancelled;
            }
        });
        if let Some(run) = self.queue.lock().unwrap().as_ref() {
            let _ = run.cancel.send(true);
        }
        st
    }

    // ---------- CitizenFX log → events ----------

    pub fn connection(&self) -> Option<ConnectionInfo> {
        self.connection.lock().unwrap().clone()
    }

    /// Server for a connect target: join code, listed endpoint, a stored server, or our own join.
    fn resolve_target(&self, target: Option<&str>) -> Option<Server> {
        let target = target?;
        if let Some(Address::CfxJoin(code)) = Address::parse(target) {
            return self.current(&code);
        }
        if let Some(s) = self.index.read().unwrap().by_endpoint(target).cloned() {
            return Some(s);
        }
        if let Some(s) = self.stored.lock().unwrap().values().find(|s| s.connect_endpoints.iter().any(|e| e.eq_ignore_ascii_case(target))).cloned() {
            return Some(s);
        }
        let key = self.db.lock().unwrap().key_for_log_endpoint(target).ok().flatten()?;
        self.current(&key)
    }

    /// Publishes what the log says (also used by tests).
    pub fn on_conn_event(&self, ev: ConnEvent) {
        let now = l911_core::now_ms();
        match ev {
            ConnEvent::Connected { target, build, onesync } => {
                // The address the client used; for joins from FiveM's own browser the log has none,
                // so fall back to the target of our own recent JoinRequested.
                let target = target.or_else(|| self.last_join.lock().unwrap().as_ref().filter(|(_, at)| now - at < 10 * 60_000).map(|(t, _)| t.clone()));
                let server = self.resolve_target(target.as_deref());
                let endpoint = target.clone().or_else(|| server.as_ref().map(|s| format!("cfx.re/join/{}", s.key)));
                let Some(endpoint) = endpoint else {
                    tracing::info!("connected to a server the log does not name");
                    return;
                };
                let kind = classify(&endpoint, EndpointSource::Log, &self.rules.proxies, self.geo()).kind;
                let name = server.as_ref().map(|s| s.project_name.clone().unwrap_or_else(|| s.name_plain.clone()));
                if let Some(s) = &server {
                    if matches!(Address::parse(&endpoint), Some(Address::Ip(..))) {
                        let _ = self.db.lock().unwrap().touch_endpoint(&s.key, &endpoint, "log", now);
                        self.log_endpoints.lock().unwrap().insert(s.key.clone(), endpoint.clone());
                    }
                }
                let info = ConnectionInfo {
                    state: ConnectionState::Connected,
                    endpoint: Some(endpoint.clone()),
                    endpoint_kind: Some(kind),
                    server_key: server.as_ref().map(|s| s.key.clone()),
                    server_name: name.clone(),
                    build: build.or(server.as_ref().and_then(|s| s.enforce_build)),
                    onesync,
                    since: now,
                    ping_ms: None,
                };
                self.record_connect(&info, now);
                *self.connection.lock().unwrap() = Some(info.clone());
                self.core.events.publish(CoreEvent::ServerConnected {
                    endpoint,
                    endpoint_kind: kind,
                    server_key: info.server_key.clone(),
                    server_name: name,
                    build: info.build,
                    pure_level: server.as_ref().and_then(|s| s.pure_level),
                    at: now,
                });
                (self.emit)(EV_CONNECTION, serde_json::to_value(&info).unwrap_or_default());
            }
            ConnEvent::Disconnected { target, reason } => {
                let prev = self.connection.lock().unwrap().take();
                self.core.ping.clear();
                if let Some(id) = self.conn_row.lock().unwrap().take() {
                    if let Err(e) = self.db.lock().unwrap().conn_close(id, now, reason.as_deref()) {
                        tracing::warn!(%e, "connection end not saved");
                    }
                }
                let endpoint = prev.and_then(|c| c.endpoint).or(target);
                if let Some(endpoint) = endpoint {
                    self.core.events.publish(CoreEvent::ServerDisconnected { endpoint, reason, at: now });
                }
                (self.emit)(EV_CONNECTION, Value::Null);
            }
            ConnEvent::Failed { target, reason } => {
                (self.emit)(EV_CONNECTION, json!({ "failed": true, "endpoint": target, "reason": reason }));
            }
        }
    }

    /// Opens the `connections` row of a new connection, or keeps the open one when the same
    /// connection is announced again (launcher restart while connected).
    fn record_connect(&self, info: &ConnectionInfo, now: i64) {
        let db = self.db.lock().unwrap();
        let endpoint = info.endpoint.as_deref().unwrap_or_default();
        let r = (|| {
            let id = match db.conn_open_for(endpoint)? {
                Some(id) => {
                    db.conn_touch(id, now)?;
                    if let Some(k) = &info.server_key {
                        db.conn_set_server(id, k, info.server_name.as_deref())?;
                    }
                    id
                }
                None => db.conn_open(
                    &NewConnection {
                        endpoint: info.endpoint.as_deref(),
                        endpoint_kind: info.endpoint_kind,
                        server_key: info.server_key.as_deref(),
                        server_name: info.server_name.as_deref(),
                        build: info.build,
                    },
                    now,
                )?,
            };
            db.conn_close_stale(Some(id))?;
            Ok::<_, DbError>(id)
        })();
        match r {
            Ok(id) => *self.conn_row.lock().unwrap() = Some(id),
            Err(e) => tracing::warn!(%e, "connection not saved"),
        }
    }

    /// Connection history overlapping `[since, until]` (Unix ms), oldest first. Rows that were
    /// stored without a server (log import before the list was loaded) are named now when the
    /// address or join code is known.
    pub fn connections(&self, since: i64, until: i64) -> Result<Vec<ConnectionRecord>, ErrorPayload> {
        let live = *self.conn_row.lock().unwrap();
        let mut rows = self.db.lock().unwrap().connections(since, until, live)?;
        for r in rows.iter_mut().filter(|r| r.server_key.is_none() || r.server_name.is_none()) {
            let server = match &r.server_key {
                Some(k) => self.current(k),
                None => self.resolve_target(r.endpoint.as_deref()),
            };
            if let Some(s) = server {
                r.server_name.get_or_insert_with(|| s.project_name.clone().unwrap_or_else(|| s.name_plain.clone()));
                r.server_key.get_or_insert(s.key);
            }
        }
        Ok(rows)
    }

    /// One-time, read-only import of the CitizenFX logs FiveM already wrote into the connection
    /// history (files imported before are skipped; the file the running game writes is left for
    /// the live tailer). Stays that overlap a stored row are skipped.
    pub fn import_logs(&self, dir: &std::path::Path) -> Result<LogImportReport, ErrorPayload> {
        let mut files: Vec<(String, PathBuf)> = std::fs::read_dir(dir)
            .map_err(|e| err("servers.logs_unreadable", e.to_string()))?
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_str()?.to_string();
                log_file_start_ms(&name).map(|_| (name, e.path()))
            })
            .collect();
        files.sort();
        if self.core.is_running() {
            files.pop();
        }
        let mut rep = LogImportReport::default();
        let now = l911_core::now_ms();
        for (name, path) in files {
            if self.db.lock().unwrap().log_imported(&name)? {
                continue;
            }
            let Some(start) = log_file_start_ms(&name) else { continue };
            let text = match std::fs::metadata(&path) {
                Ok(m) if m.len() <= MAX_IMPORT_LOG => std::fs::read(&path).map(|b| String::from_utf8_lossy(&b).into_owned()),
                Ok(_) => Ok(String::new()),
                Err(e) => Err(e),
            };
            let text = match text {
                Ok(t) => t,
                Err(e) => {
                    tracing::debug!(%e, file = %name, "log not readable, retried next start");
                    continue;
                }
            };
            let mut added = 0u32;
            for c in connections_from_log(&self.rules.logs, &text, start) {
                let server = self.resolve_target(c.target.as_deref());
                let endpoint = c.target.clone().or_else(|| server.as_ref().map(|s| format!("cfx.re/join/{}", s.key)));
                let kind = endpoint.as_deref().map(|e| classify(e, EndpointSource::Log, &self.rules.proxies, self.geo()).kind);
                let name = server.as_ref().map(|s| s.project_name.clone().unwrap_or_else(|| s.name_plain.clone()));
                let row = NewConnection {
                    endpoint: endpoint.as_deref(),
                    endpoint_kind: kind,
                    server_key: server.as_ref().map(|s| s.key.as_str()),
                    server_name: name.as_deref(),
                    build: c.build,
                };
                if self.db.lock().unwrap().conn_insert_log(&row, c.connected_at, c.disconnected_at, c.reason.as_deref())? {
                    added += 1;
                } else {
                    rep.skipped += 1;
                }
            }
            self.db.lock().unwrap().mark_log_imported(&name, added, now)?;
            rep.files += 1;
            rep.added += added;
        }
        Ok(rep)
    }

    /// Latency to `key`: the live measurement when the game is connected to it, else a fresh ping.
    pub async fn latency(&self, key: &str) -> Result<Option<u32>, ErrorPayload> {
        let live = self.connection().filter(|c| c.server_key.as_deref() == Some(key)).and_then(|c| c.ping_ms);
        if let Some(ms) = live.filter(|_| self.core.ping.get(l911_core::now_ms()).is_some()) {
            return Ok(Some(ms));
        }
        let s = self.current(key).ok_or_else(|| err("servers.unknown_server", key))?;
        Ok(self.ping(&s).await)
    }

    /// Where to ping the live connection: the address the client used, else the server's own.
    fn live_ping_target(&self, c: &ConnectionInfo) -> Option<(String, u16)> {
        if let Some(t) = c.endpoint.as_deref().and_then(Address::parse).and_then(|a| a.tcp_target()) {
            return Some(t);
        }
        let s = c.server_key.as_deref().and_then(|k| self.current(k))?;
        Self::ping_target(&s)
    }

    /// One round of the live ping loop (public for tests): measures, publishes to `core.ping`,
    /// updates the connection (UI event) and the row's heartbeat.
    pub async fn live_ping_once(&self, heartbeat: bool) -> Option<u32> {
        let Some(c) = self.connection() else {
            self.core.ping.clear();
            return None;
        };
        let ms = match self.live_ping_target(&c) {
            Some((host, port)) => tcp_ping_n(&host, port, 2).await,
            None => None,
        };
        let now = l911_core::now_ms();
        self.core.ping.set(ms, now);
        if let (Some(ms), Some(k)) = (ms, &c.server_key) {
            self.pings.lock().unwrap().insert(k.clone(), ms);
        }
        let info = {
            let mut cur = self.connection.lock().unwrap();
            // Still the same connection (it may have ended while we waited).
            let Some(cur) = cur.as_mut().filter(|x| x.since == c.since) else { return ms };
            if ms.is_some() {
                cur.ping_ms = ms;
            }
            cur.clone()
        };
        (self.emit)(EV_CONNECTION, serde_json::to_value(&info).unwrap_or_default());
        if heartbeat {
            if let Some(id) = *self.conn_row.lock().unwrap() {
                let _ = self.db.lock().unwrap().conn_touch(id, now);
            }
        }
        ms
    }

    /// Follows the CitizenFX log forever (1 s polls; cheap when nothing changed).
    async fn tail_logs(self: Arc<Self>) {
        let mut tailer: Option<LogTailer> = None;
        let mut session = Session::default();
        let mut first = true;
        let mut bus = self.core.events.subscribe();
        loop {
            // Bus events that end a session or tell us the target.
            loop {
                match bus.try_recv() {
                    Ok(CoreEvent::JoinRequested { target }) => *self.last_join.lock().unwrap() = Some((target, l911_core::now_ms())),
                    Ok(CoreEvent::GameExited { .. }) => {
                        if let Some(ev) = session.end("game_exited") {
                            self.on_conn_event(ev);
                        }
                    }
                    Ok(_) => {}
                    Err(tokio::sync::broadcast::error::TryRecvError::Lagged(_)) => {}
                    Err(_) => break,
                }
            }
            if tailer.is_none() {
                if let Ok(p) = self.core.paths() {
                    tailer = Some(LogTailer::new(p.logs_dir()));
                }
            }
            if let Some(t) = tailer.as_mut() {
                match t.poll() {
                    Ok(tail) => {
                        if tail.new_file && !first {
                            if let Some(ev) = session.end("new_session") {
                                self.on_conn_event(ev);
                            }
                        }
                        let mut events = Vec::new();
                        for line in &tail.lines {
                            for sig in parse_line(&self.rules.logs, line) {
                                events.extend(session.feed(sig));
                            }
                        }
                        if first {
                            // Startup: rebuild state silently; only a connection that is still live counts.
                            if session.is_connected() && self.core.is_running() {
                                self.on_conn_event(ConnEvent::Connected { target: session.target.clone(), build: session.build, onesync: session.onesync });
                            } else {
                                if !self.core.is_running() {
                                    session = Session::default();
                                }
                                // A stay left open by a launcher that was killed ends where it was last seen.
                                let _ = self.db.lock().unwrap().conn_close_stale(None);
                            }
                        } else {
                            for ev in events {
                                self.on_conn_event(ev);
                            }
                        }
                        if t.current().is_some() {
                            first = false;
                        }
                    }
                    Err(e) => tracing::debug!(%e, "log poll failed"),
                }
            }
            tokio::time::sleep(LOG_POLL).await;
        }
    }

    // ---------- background ----------

    /// Called by every command the UI uses to show server data.
    pub fn ui_request(&self) {
        if !self.ui_seen.swap(true, Ordering::SeqCst) {
            self.ui_wake.notify_one();
        }
    }

    /// Starts every background loop. Called once from the plugin's `setup`.
    pub fn start(self: &Arc<Self>) {
        let bus = self.core.events.clone();
        let me = self.clone();
        l911_core::services::spawn_supervised("servers_list", bus.clone(), move || {
            let me = me.clone();
            async move {
                let cached = {
                    let m = me.clone();
                    tokio::task::spawn_blocking(move || m.load_cache()).await.ok().flatten()
                };
                if !me.ui_seen.load(Ordering::SeqCst) {
                    me.ui_wake.notified().await;
                }
                let fresh = cached.is_some_and(|at| l911_core::now_ms() - at < LIST_REFRESH.as_millis() as i64);
                if fresh {
                    tokio::time::sleep(LIST_REFRESH).await;
                }
                loop {
                    if let Err(e) = me.refresh_list().await {
                        tracing::warn!(code = %e.code, detail = ?e.detail, "server list refresh failed");
                        tokio::time::sleep(Duration::from_secs(60)).await;
                        continue;
                    }
                    tokio::time::sleep(LIST_REFRESH).await;
                }
            }
        });
        let me = self.clone();
        l911_core::services::spawn_supervised("servers_favorites", bus.clone(), move || {
            let me = me.clone();
            async move {
                tokio::time::sleep(Duration::from_secs(5)).await;
                let mut tick = 0u64;
                loop {
                    me.refresh_favorites().await;
                    if tick.is_multiple_of(SAMPLE_EVERY.as_secs() / FAVORITES_REFRESH.as_secs()) {
                        me.sample_favorites().await;
                    }
                    if tick.is_multiple_of(24 * 60) {
                        let r = me.db.lock().unwrap().compact_samples(l911_core::now_ms());
                        if let Ok((merged, deleted)) = r {
                            tracing::info!(merged, deleted, "server samples compacted");
                        }
                    }
                    tick += 1;
                    tokio::time::sleep(FAVORITES_REFRESH).await;
                }
            }
        });
        let me = self.clone();
        l911_core::services::spawn_supervised("servers_live_ping", bus.clone(), move || {
            let me = me.clone();
            async move {
                let mut n = 0u64;
                let beat = CONN_HEARTBEAT.as_secs() / LIVE_PING_EVERY.as_secs();
                loop {
                    tokio::time::sleep(LIVE_PING_EVERY).await;
                    n += 1;
                    me.live_ping_once(n.is_multiple_of(beat)).await;
                }
            }
        });
        // Connection history from the logs FiveM wrote before (once per file, in the background).
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            // After start-up work, before anyone is likely to open Stats.
            tokio::time::sleep(Duration::from_secs(5)).await;
            let Ok(paths) = me.core.paths() else { return };
            let dir = paths.logs_dir();
            let m = me.clone();
            match tokio::task::spawn_blocking(move || m.import_logs(&dir)).await {
                Ok(Ok(r)) if r.files > 0 => tracing::info!(files = r.files, added = r.added, skipped = r.skipped, "connection history imported from logs"),
                Ok(Ok(_)) => {}
                Ok(Err(e)) => tracing::debug!(code = %e.code, detail = ?e.detail, "log import skipped"),
                Err(e) => tracing::warn!(%e, "log import task failed"),
            }
        });
        let me = self.clone();
        l911_core::services::spawn_supervised("servers_log_tailer", bus, move || me.clone().tail_logs());
    }
}

/// Player list from `players.json` / single `Data.players`. `None` when the server hides it:
/// an empty list while people are online, or placeholders (every entry id 0 and ping 0).
pub fn players_from(items: &[Value], clients: u32) -> Option<Vec<PlayerInfo>> {
    let mut out: Vec<PlayerInfo> = items
        .iter()
        .map(|p| PlayerInfo {
            id: num_of(p, "id").unwrap_or(0),
            name: crate::text::clip(&crate::text::strip_codes(&str_of(p, "name").unwrap_or_default()), 64),
            ping: num_of(p, "ping").unwrap_or(0),
        })
        .collect();
    if out.is_empty() && clients > 0 {
        return None;
    }
    if out.len() > 1 && out.iter().all(|p| p.id == 0 && p.ping == 0) {
        return None;
    }
    out.sort_by_key(|p| p.id);
    Some(out)
}

// ---------- preflight step 20 ----------

/// SYSTEM.md 1.5 step 2: server status (`info.json` + `dynamic.json`, 3 s) → hint for later steps.
pub struct ServerStatusStep(pub std::sync::Weak<Servers>);

impl ServerStatusStep {
    async fn status(servers: &Servers, key: &str) -> Result<Server, ErrorPayload> {
        let mut s = servers.current(key).ok_or_else(|| err("servers.unknown_server", key))?;
        if let Some(base) = Servers::http_base(&s) {
            let (info, dynamic) = tokio::join!(
                servers.api.server_json(&base, "info.json", STATUS_TIMEOUT),
                servers.api.server_json(&base, "dynamic.json", STATUS_TIMEOUT)
            );
            if let Ok(info) = info {
                servers.enricher().apply_info(&mut s, &info, l911_core::now_ms());
                if let Some((c, m)) = dynamic.ok().as_ref().and_then(parse_dynamic) {
                    s.clients = c;
                    if m > 0 {
                        s.max_clients = m;
                    }
                }
                servers.store(&s)?;
                return Ok(s);
            }
        }
        match tokio::time::timeout(STATUS_TIMEOUT, servers.fetch_details(key, Duration::from_secs(10))).await {
            Ok(r) => r,
            Err(_) => Err(ApiError::Timeout.into()),
        }
    }
}

#[async_trait]
impl PreflightStep for ServerStatusStep {
    fn id(&self) -> &str {
        "servers.status"
    }
    fn order(&self) -> u16 {
        order::SERVER_STATUS
    }
    async fn run(&self, ctx: &PreflightCtx) -> Result<StepOutcome, ErrorPayload> {
        let Some(servers) = self.0.upgrade() else {
            return Ok(StepOutcome::Skipped("servers_unavailable".into()));
        };
        let Some(target) = ctx.target.as_ref() else {
            return Ok(StepOutcome::Skipped("no_server".into()));
        };
        let target = target.as_target();
        let Some(known) = servers.resolve_target(Some(&target)) else {
            ctx.set_server(ServerHint { endpoint: Some(target), ..Default::default() });
            return Ok(StepOutcome::Skipped("unknown_server".into()));
        };
        let (s, fresh) = match Self::status(&servers, &known.key).await {
            Ok(s) => (s, true),
            Err(e) => {
                tracing::info!(code = %e.code, "server status unavailable, using saved data");
                (known, false)
            }
        };
        ctx.set_server(ServerHint {
            server_key: Some(s.key.clone()),
            server_name: Some(s.project_name.clone().unwrap_or_else(|| s.name_plain.clone())),
            endpoint: Some(target),
            required_build: s.enforce_build,
            pure_level: s.pure_level,
        });
        let players = format!("players:{}/{}", s.clients, s.max_clients);
        Ok(if !fresh {
            StepOutcome::Warning(format!("saved_data;{players}"))
        } else if s.max_clients > 0 && s.clients >= s.max_clients {
            StepOutcome::Warning(format!("server_full;{players}"))
        } else {
            StepOutcome::Ok(Some(players))
        })
    }
}
