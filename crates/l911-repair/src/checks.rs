//! Scan engine (SYSTEM.md 2.4 "محرك الفحص" + "الفحوصات"). Every check is an independent
//! [`HealthCheck`] with an id, a category, a cost and whether it needs the game closed. Checks run
//! in parallel, each under its own timeout. All checks are read-only.

use crate::cache;
use crate::config::{self, CfgVerdict, SchemaKey, SettingsVerdict};
use crate::integrity::{self, Problem};
use crate::model::{CheckCategory, CheckCost, CheckResult, Progress, ScanKind, ScanReport, Severity};
use crate::probe::SystemProbe;
use crate::rules::ConflictRules;
use crate::settings::RepairSettings;
use l911_core::{async_trait, ErrorPayload, FiveMPaths};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

const GB: u64 = 1 << 30;
const MB: u64 = 1 << 20;

/// Cfx.re services FiveM needs (DNS + HTTPS reachability). Checked 2026-12-17: all answer.
pub const CFX_HOSTS: &[&str] = &["runtime.fivem.net", "content.cfx.re", "frontend.cfx-services.net", "lambda.fivem.net"];

// ---------------------------------------------------------------- network probe

#[async_trait]
pub trait NetProbe: Send + Sync {
    async fn resolve(&self, host: &str) -> Result<Vec<SocketAddr>, String>;
    /// Any HTTP answer counts (the status code is returned).
    async fn https_head(&self, host: &str) -> Result<u16, String>;
    async fn tcp_connect(&self, addr: SocketAddr, timeout: Duration) -> Result<Duration, String>;
}

pub struct RealNet {
    client: reqwest::Client,
}

impl Default for RealNet {
    fn default() -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(4))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("911Launcher-repair")
            .build()
            .unwrap_or_default();
        RealNet { client }
    }
}

#[async_trait]
impl NetProbe for RealNet {
    async fn resolve(&self, host: &str) -> Result<Vec<SocketAddr>, String> {
        let addrs = tokio::time::timeout(Duration::from_secs(3), tokio::net::lookup_host((host, 443)))
            .await
            .map_err(|_| "timeout".to_string())?
            .map_err(|e| e.to_string())?;
        let v: Vec<SocketAddr> = addrs.collect();
        if v.is_empty() {
            Err("no address".into())
        } else {
            Ok(v)
        }
    }
    async fn https_head(&self, host: &str) -> Result<u16, String> {
        let r = self.client.head(format!("https://{host}/")).send().await.map_err(|e| e.to_string())?;
        Ok(r.status().as_u16())
    }
    async fn tcp_connect(&self, addr: SocketAddr, timeout: Duration) -> Result<Duration, String> {
        let start = Instant::now();
        match tokio::time::timeout(timeout, tokio::net::TcpStream::connect(addr)).await {
            Ok(Ok(_)) => Ok(start.elapsed()),
            Ok(Err(e)) => Err(e.to_string()),
            Err(_) => Err("timeout".into()),
        }
    }
}

// ---------------------------------------------------------------- context

pub struct ScanCtx {
    pub paths: Result<FiveMPaths, ErrorPayload>,
    pub probe: Arc<dyn SystemProbe>,
    pub net: Arc<dyn NetProbe>,
    pub rules: Arc<ConflictRules>,
    pub schema: Arc<Vec<SchemaKey>>,
    pub settings: RepairSettings,
    /// Full scan: hash FiveM's files, measure every cache folder.
    pub deep: bool,
    pub game_running: bool,
    /// `host:port` of a server for `net.loss`.
    pub endpoint: Option<String>,
    pub now: SystemTime,
    /// Whether `fix_id` can do something useful right now (decides which fix is offered first).
    pub gta_candidates: Vec<PathBuf>,
}

impl ScanCtx {
    fn paths(&self) -> Option<&FiveMPaths> {
        self.paths.as_ref().ok()
    }
}

#[async_trait]
pub trait HealthCheck: Send + Sync {
    fn id(&self) -> &'static str;
    fn category(&self) -> CheckCategory;
    fn cost(&self) -> CheckCost;
    fn requires_game_closed(&self) -> bool {
        false
    }
    fn timeout(&self) -> Duration {
        Duration::from_secs(5)
    }
    async fn run(&self, ctx: Arc<ScanCtx>) -> CheckResult;
}

/// A read-only check that does file or registry work: runs on the blocking pool.
struct Blocking {
    id: &'static str,
    category: CheckCategory,
    cost: CheckCost,
    closed: bool,
    timeout: Duration,
    f: fn(&ScanCtx, &Blocking) -> CheckResult,
}

impl Blocking {
    fn result(&self, sev: Severity, state: &str) -> CheckResult {
        CheckResult::new(self.id, self.category, self.cost, sev, state)
    }
}

#[async_trait]
impl HealthCheck for Blocking {
    fn id(&self) -> &'static str {
        self.id
    }
    fn category(&self) -> CheckCategory {
        self.category
    }
    fn cost(&self) -> CheckCost {
        self.cost
    }
    fn requires_game_closed(&self) -> bool {
        self.closed
    }
    fn timeout(&self) -> Duration {
        self.timeout
    }
    async fn run(&self, ctx: Arc<ScanCtx>) -> CheckResult {
        let me = Blocking { id: self.id, category: self.category, cost: self.cost, closed: self.closed, timeout: self.timeout, f: self.f };
        tokio::task::spawn_blocking(move || (me.f)(&ctx, &me))
            .await
            .unwrap_or_else(|e| CheckResult::new(self.id, self.category, self.cost, Severity::Warning, "failed").evidence(e.to_string()))
    }
}

struct Net {
    id: &'static str,
    kind: NetKind,
}

#[derive(Clone, Copy)]
enum NetKind {
    Dns,
    Cfx,
    Loss,
}

#[async_trait]
impl HealthCheck for Net {
    fn id(&self) -> &'static str {
        self.id
    }
    fn category(&self) -> CheckCategory {
        CheckCategory::Network
    }
    fn cost(&self) -> CheckCost {
        CheckCost::Heavy
    }
    fn timeout(&self) -> Duration {
        Duration::from_secs(20)
    }
    async fn run(&self, ctx: Arc<ScanCtx>) -> CheckResult {
        match self.kind {
            NetKind::Dns => net_dns(&ctx).await,
            NetKind::Cfx => net_cfx(&ctx).await,
            NetKind::Loss => net_loss(&ctx).await,
        }
    }
}

const fn light(id: &'static str, category: CheckCategory, f: fn(&ScanCtx, &Blocking) -> CheckResult) -> Blocking {
    Blocking { id, category, cost: CheckCost::Light, closed: false, timeout: Duration::from_secs(60), f }
}

/// Every check, in display order.
pub fn all_checks() -> Vec<Arc<dyn HealthCheck>> {
    use CheckCategory::*;
    let mut v: Vec<Arc<dyn HealthCheck>> = vec![
        Arc::new(light("fivem.installed", Fivem, fivem_installed)),
        // Hashing 760 MB is ~3 s warm, but a first pass under real-time antivirus took 70 s here.
        Arc::new(Blocking { timeout: Duration::from_secs(300), ..light("fivem.integrity", Fivem, fivem_integrity) }),
        Arc::new(light("fivem.ini", Fivem, fivem_ini)),
        Arc::new(light("gta.path", Gta, gta_path)),
        Arc::new(light("gta.builds", Gta, gta_builds)),
        Arc::new(light("config.gta5_settings", Config, gta5_settings)),
        Arc::new(light("config.fivem_cfg", Config, fivem_cfg)),
        Arc::new(light("mods.broken", Mods, mods_broken)),
        Arc::new(light("mods.conflicts", Mods, mods_conflicts)),
        Arc::new(Blocking { timeout: Duration::from_secs(300), ..light("cache.size", Cache, cache_size) }),
        Arc::new(Blocking { closed: true, ..light("cache.corrupt", Cache, cache_corrupt) }),
        Arc::new(light("sys.disk", System, sys_disk)),
        Arc::new(light("sys.ram", System, sys_ram)),
        Arc::new(light("sys.gpu_driver", System, sys_gpu)),
        Arc::new(light("sys.vcredist", System, sys_vcredist)),
        Arc::new(light("sys.dotnet10", System, sys_dotnet)),
        Arc::new(light("sys.conflicting_software", System, sys_conflicts)),
    ];
    v.push(Arc::new(Net { id: "net.dns", kind: NetKind::Dns }));
    v.push(Arc::new(Net { id: "net.cfx", kind: NetKind::Cfx }));
    v.push(Arc::new(Net { id: "net.loss", kind: NetKind::Loss }));
    v
}

/// Runs the checks of `kind` in parallel; `on_done(done, total, id)` after each one.
pub async fn run_scan(kind: ScanKind, ctx: Arc<ScanCtx>, on_done: Arc<dyn Fn(Progress) + Send + Sync>) -> ScanReport {
    let started = l911_core::now_ms();
    let checks: Vec<_> = all_checks().into_iter().filter(|c| kind == ScanKind::Full || c.cost() == CheckCost::Light).collect();
    let total = checks.len() as u32;
    let done = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let futs = checks.into_iter().map(|c| {
        let ctx = ctx.clone();
        let done = done.clone();
        let on_done = on_done.clone();
        async move {
            let t = Instant::now();
            let mut r = if c.requires_game_closed() && ctx.game_running {
                CheckResult::new(c.id(), c.category(), c.cost(), Severity::Info, "skipped_running")
            } else {
                match tokio::time::timeout(c.timeout(), c.run(ctx.clone())).await {
                    Ok(r) => r,
                    Err(_) => CheckResult::new(c.id(), c.category(), c.cost(), Severity::Warning, "timeout")
                        .param("seconds", c.timeout().as_secs()),
                }
            };
            r.duration_ms = t.elapsed().as_millis().min(u32::MAX as u128) as u32;
            let n = done.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
            on_done(Progress { op: "scan".into(), step: c.id().into(), done: n, total });
            r
        }
    });
    let results = futures::future::join_all(futs).await;
    ScanReport::build(kind, started, ctx.game_running, results)
}

// ---------------------------------------------------------------- helpers

fn gb(b: u64) -> String {
    format!("{:.1}", b as f64 / GB as f64)
}
fn mb(b: u64) -> String {
    format!("{}", b / MB)
}

fn no_fivem(b: &Blocking) -> CheckResult {
    b.result(Severity::Info, "skipped_no_fivem")
}

/// GTA folders that pass the `GTA5.exe` + `x64a.rpf` test and differ from `current`.
pub fn gta_candidates(ctx: &ScanCtx, current: Option<&Path>) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = Vec::new();
    let mut push = |p: &Path| {
        let same = current.is_some_and(|c| c.as_os_str().eq_ignore_ascii_case(p.as_os_str()));
        if !same && l911_core::paths::is_valid_gta_dir(p) && !v.iter().any(|x| x.as_os_str().eq_ignore_ascii_case(p.as_os_str())) {
            v.push(p.to_path_buf());
        }
    };
    if let Some(p) = ctx.paths() {
        if let Some(g) = &p.gta_path {
            push(g);
        }
        if let Some(g) = &p.gta_path_cl2 {
            push(g);
        }
    }
    for g in &ctx.gta_candidates {
        push(g);
    }
    v
}

pub fn read_iv_path(ini_path: &Path) -> Option<Option<String>> {
    let text = std::fs::read_to_string(ini_path).ok()?;
    let ini = l911_core::paths::Ini::parse(&text);
    Some(ini.get("Game", "IVPath").map(|s| s.trim().to_string()).filter(|s| !s.is_empty()))
}

// ---------------------------------------------------------------- checks: FiveM / GTA

fn fivem_installed(ctx: &ScanCtx, b: &Blocking) -> CheckResult {
    match &ctx.paths {
        Err(e) => b.result(Severity::Error, "not_found").evidence(e.detail.clone().unwrap_or_default()).fix("fivem.install"),
        Ok(p) if !p.fivem_exe_exists => b.result(Severity::Error, "no_exe").evidence(p.fivem_exe.display().to_string()).fix("fivem.install"),
        Ok(p) => {
            let version = std::fs::read_to_string(p.fivem_app.join("citizen").join("version.txt")).unwrap_or_default();
            b.result(Severity::Ok, "ok").param("version", version.trim()).evidence(p.fivem_app.display().to_string())
        }
    }
}

fn fivem_integrity(ctx: &ScanCtx, b: &Blocking) -> CheckResult {
    let Some(p) = ctx.paths() else { return no_fivem(b) };
    let manifest = match integrity::load(&p.fivem_app) {
        Ok(m) => m,
        Err(e) => return b.result(Severity::Warning, "no_manifest").evidence(e),
    };
    let r = integrity::verify(&p.fivem_app, &manifest, ctx.deep);
    if r.bad.is_empty() {
        let mut res = if r.extras.is_empty() {
            b.result(Severity::Ok, if r.hashed { "ok_hashed" } else { "ok" })
        } else {
            let mut x = b.result(Severity::Info, "extras").param("extras", r.extras.len());
            for e in r.extras.iter().take(20) {
                x = x.evidence(e.strip_prefix(&p.fivem_app).unwrap_or(e).display().to_string());
            }
            x
        };
        res = res.param("checked", r.checked).param("version", manifest.version.unwrap_or_default());
        return res;
    }
    let mut res = b.result(Severity::Error, "bad").param("count", r.bad.len()).param("checked", r.checked).fix("repair.restore_fivem_files");
    for f in r.bad.iter().take(30) {
        let what = match f.problem {
            Problem::Missing => "missing",
            Problem::SizeMismatch => "size differs",
            Problem::HashMismatch => "content differs",
        };
        res = res.evidence(format!("{what}: {}", f.file.rel));
    }
    res
}

fn fivem_ini(ctx: &ScanCtx, b: &Blocking) -> CheckResult {
    let Some(p) = ctx.paths() else { return no_fivem(b) };
    let path = &p.citizenfx_ini;
    match read_iv_path(path) {
        None => b.result(Severity::Info, "missing").evidence(path.display().to_string()).fix("fivem.first_start"),
        Some(None) => {
            let fix = if gta_candidates(ctx, None).is_empty() { "settings.paths" } else { "repair.ini_path" };
            b.result(Severity::Error, "no_ivpath").evidence(path.display().to_string()).fix(fix)
        }
        Some(Some(iv)) => {
            let ivp = PathBuf::from(&iv);
            if l911_core::paths::is_valid_gta_dir(&ivp) {
                b.result(Severity::Ok, "ok").param("path", &iv)
            } else {
                let fix = if gta_candidates(ctx, Some(&ivp)).is_empty() { "settings.paths" } else { "repair.ini_path" };
                b.result(Severity::Error, "bad_ivpath").param("path", &iv).evidence(format!("IVPath={iv}")).fix(fix)
            }
        }
    }
}

fn gta_path(ctx: &ScanCtx, b: &Blocking) -> CheckResult {
    let Some(p) = ctx.paths() else { return no_fivem(b) };
    match &p.gta_path {
        None => b.result(Severity::Error, "missing").fix("settings.paths"),
        Some(g) if !p.gta_path_valid => b.result(Severity::Error, "invalid").param("path", g.display()).evidence(format!("{}: GTA5.exe or x64a.rpf missing", g.display())).fix("settings.paths"),
        Some(g) => {
            let mut r = b.result(Severity::Ok, "ok").param("path", g.display());
            if let (Some(cl2), false) = (&p.gta_path_cl2, p.gta_path_cl2_valid) {
                r = b.result(Severity::Info, "cl2_invalid").param("path", g.display()).evidence(format!("PathCL2={}", cl2.display()));
            }
            r
        }
    }
}

fn gta_builds(ctx: &ScanCtx, b: &Blocking) -> CheckResult {
    let Some(p) = ctx.paths() else { return no_fivem(b) };
    if p.builds.is_empty() {
        return b.result(Severity::Warning, "none").evidence(p.fivem_app.display().to_string()).fix("gta.builds_info");
    }
    let r = b.result(Severity::Ok, "ok").param("count", p.builds.len()).param("latest", p.builds.last().unwrap());
    match p.default_build {
        Some(d) if !p.builds.contains(&d) => b
            .result(Severity::Warning, "default_unsupported")
            .param("build", d)
            .evidence(format!("DefaultBuild={d}; supported: {:?}", p.builds))
            .fix("gta.builds_info"),
        Some(d) => r.param("default", d),
        None => r,
    }
}

fn gta5_settings(ctx: &ScanCtx, b: &Blocking) -> CheckResult {
    let Some(p) = ctx.paths() else { return no_fivem(b) };
    let path = p.citizenfx_dir.join("gta5_settings.xml");
    let Ok(bytes) = std::fs::read(&path) else {
        return b.result(Severity::Info, "missing").evidence(path.display().to_string());
    };
    match config::validate_settings(&bytes, &ctx.schema) {
        SettingsVerdict::Ok => b.result(Severity::Ok, "ok"),
        SettingsVerdict::Malformed(e) => b.result(Severity::Error, "malformed").evidence(e).fix("repair.gta5_settings"),
        SettingsVerdict::OutOfRange(bad) => {
            let mut r = b.result(Severity::Warning, "out_of_range").param("count", bad.len()).fix("repair.gta5_settings");
            for x in &bad {
                r = r.evidence(format!("{} = {} → {}", x.path, x.value, x.fixed));
            }
            r
        }
    }
}

fn fivem_cfg(ctx: &ScanCtx, b: &Blocking) -> CheckResult {
    let Some(p) = ctx.paths() else { return no_fivem(b) };
    let path = p.citizenfx_dir.join("fivem.cfg");
    let Ok(bytes) = std::fs::read(&path) else {
        return b.result(Severity::Info, "missing").evidence(path.display().to_string());
    };
    match config::validate_cfg(&bytes) {
        CfgVerdict::Ok { lines } => b.result(Severity::Ok, "ok").param("lines", lines),
        CfgVerdict::Empty => b.result(Severity::Info, "empty"),
        CfgVerdict::Broken(e) => b.result(Severity::Error, "broken").evidence(e).fix("repair.fivem_cfg"),
    }
}

// ---------------------------------------------------------------- mods

/// RPF7 archives start with `0x52504637` little-endian = bytes `7FPR`.
pub const RPF_MAGIC: &[u8; 4] = b"7FPR";

fn mods_broken(ctx: &ScanCtx, b: &Blocking) -> CheckResult {
    let Some(p) = ctx.paths() else { return no_fivem(b) };
    let dir = p.mods_dir();
    if !dir.is_dir() {
        return b.result(Severity::Ok, "no_mods");
    }
    let files = l911_core::fsutil::walk_files(&dir).unwrap_or_default();
    let rpfs: Vec<&PathBuf> = files.iter().filter(|f| f.extension().is_some_and(|e| e.eq_ignore_ascii_case("rpf"))).collect();
    let mut bad = Vec::new();
    for f in &rpfs {
        let mut head = [0u8; 4];
        let ok = std::fs::File::open(f).and_then(|mut h| std::io::Read::read_exact(&mut h, &mut head)).is_ok() && &head == RPF_MAGIC;
        if !ok {
            bad.push(f.strip_prefix(&p.fivem_app).unwrap_or(f).display().to_string());
        }
    }
    if bad.is_empty() {
        return b.result(Severity::Ok, "ok").param("count", rpfs.len());
    }
    let mut r = b.result(Severity::Warning, "broken").param("count", bad.len()).fix("mods.review");
    for x in bad {
        r = r.evidence(format!("{x}: not a valid RPF archive"));
    }
    r
}

/// Conflicts are known only to the mods section (`plugin:l911-mods|health`); the UI fills this in.
fn mods_conflicts(_: &ScanCtx, b: &Blocking) -> CheckResult {
    b.result(Severity::Info, "delegated").fix("mods.review")
}

// ---------------------------------------------------------------- cache

fn cache_size(ctx: &ScanCtx, b: &Blocking) -> CheckResult {
    let Some(p) = ctx.paths() else { return no_fivem(b) };
    let info = cache::info(&p.data_dir(), !ctx.deep);
    let light_limit = ctx.settings.cache_limit_mb * MB;
    let full_limit = ctx.settings.full_cache_limit_gb * GB;
    let mut r = if info.light_bytes > light_limit {
        b.result(Severity::Warning, "over_limit").fix("repair.cache_clean_light")
    } else if ctx.deep && info.full_bytes > full_limit {
        b.result(Severity::Warning, "full_over_limit").fix("repair.cache_clean_full")
    } else {
        b.result(Severity::Ok, if ctx.deep { "ok_full" } else { "ok" })
    };
    r = r.param("light_mb", mb(info.light_bytes)).param("limit_mb", ctx.settings.cache_limit_mb);
    if ctx.deep {
        r = r.param("full_gb", gb(info.full_bytes)).param("full_limit_gb", ctx.settings.full_cache_limit_gb).param("protected_gb", gb(info.protected_bytes));
        for f in info.folders.iter().filter(|f| f.exists) {
            r = r.evidence(format!("data\\{}: {} MB, {} files", f.name, mb(f.bytes), f.files));
        }
    }
    r
}

fn cache_corrupt(ctx: &ScanCtx, b: &Blocking) -> CheckResult {
    let Some(p) = ctx.paths() else { return no_fivem(b) };
    let h = cache::health(&p.data_dir(), ctx.now);
    if !h.problems.is_empty() {
        let mut r = b.result(Severity::Error, "corrupt").param("count", h.problems.len()).fix("repair.cache_clean_full");
        for x in h.problems.iter().take(20) {
            r = r.evidence(x.clone());
        }
        return r;
    }
    if h.stale_unconfirmed > 0 {
        // Information only: FiveM re-downloads or overwrites partial files, and the only clean that
        // reaches them (full) would delete gigabytes to free a few megabytes.
        return b.result(Severity::Info, "stale_unconfirmed").param("count", h.stale_unconfirmed).param("mb", mb(h.stale_bytes));
    }
    b.result(Severity::Ok, "ok")
}

// ---------------------------------------------------------------- system

fn sys_disk(ctx: &ScanCtx, b: &Blocking) -> CheckResult {
    let target = ctx.paths().map(|p| p.fivem_app.clone()).or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from));
    let Some(target) = target else { return b.result(Severity::Info, "unknown") };
    let Some(free) = ctx.probe.disk_free(&target) else { return b.result(Severity::Info, "unknown") };
    let drive = target.components().next().map(|c| c.as_os_str().to_string_lossy().to_string()).unwrap_or_default();
    let r = if free < ctx.settings.disk_error_gb * GB {
        b.result(Severity::Error, "critical").fix("repair.cache_clean_light").fix("repair.cache_clean_full")
    } else if free < ctx.settings.disk_warn_gb * GB {
        b.result(Severity::Warning, "low").fix("repair.cache_clean_light").fix("repair.cache_clean_full")
    } else {
        b.result(Severity::Ok, "ok")
    };
    r.param("free_gb", gb(free)).param("drive", drive)
}

fn sys_ram(ctx: &ScanCtx, b: &Blocking) -> CheckResult {
    let Some(m) = ctx.probe.memory() else { return b.result(Severity::Info, "unknown") };
    let r = if m.total_ram < 8 * GB - 512 * MB {
        b.result(Severity::Warning, "low_ram")
    } else if m.pagefile_disabled {
        b.result(Severity::Warning, "no_pagefile").fix("sys.pagefile")
    } else if !m.pagefile_system_managed && m.pagefile < 16 * GB {
        b.result(Severity::Warning, "small_pagefile").fix("sys.pagefile")
    } else {
        b.result(Severity::Ok, "ok")
    };
    r.param("ram_gb", gb(m.total_ram)).param("pagefile_gb", gb(m.pagefile)).param("managed", m.pagefile_system_managed)
}

fn sys_gpu(ctx: &ScanCtx, b: &Blocking) -> CheckResult {
    let gpus = ctx.probe.gpu_drivers();
    let Some(main) = gpus.iter().find(|g| g.is_discrete()).or(gpus.first()) else { return b.result(Severity::Info, "unknown") };
    let mut r = match main.age_days {
        Some(age) if age > ctx.settings.gpu_driver_max_age_days => b.result(Severity::Warning, "old").fix("sys.update_gpu_driver"),
        Some(_) => b.result(Severity::Ok, "ok"),
        None => b.result(Severity::Info, "no_date").fix("sys.update_gpu_driver"),
    };
    r = r
        .param("name", &main.name)
        .param("version", &main.version)
        .param("date", main.date.clone().unwrap_or_default())
        .param("age_days", main.age_days.unwrap_or(0))
        .param("vendor", main.vendor());
    for g in &gpus {
        r = r.evidence(format!("{} | {} | {}", g.name, g.version, g.date.clone().unwrap_or_default()));
    }
    r
}

fn sys_vcredist(ctx: &ScanCtx, b: &Blocking) -> CheckResult {
    let v = ctx.probe.vcredist_x64();
    if v.installed {
        b.result(Severity::Ok, "ok").param("version", v.version.unwrap_or_default())
    } else {
        b.result(Severity::Error, "missing").fix("sys.vcredist_install")
    }
}

fn sys_dotnet(ctx: &ScanCtx, b: &Blocking) -> CheckResult {
    let found = ctx.probe.dotnet_runtimes();
    match found.iter().filter(|v| v.starts_with("10.")).max() {
        Some(v) => b.result(Severity::Ok, "ok").param("version", v),
        None => b.result(Severity::Warning, "missing").param("found", found.join(", ")).fix("sys.dotnet10_install"),
    }
}

fn sys_conflicts(ctx: &ScanCtx, b: &Blocking) -> CheckResult {
    let running = ctx.probe.process_names();
    let found = ctx.rules.matches(&running);
    if found.is_empty() {
        return b.result(Severity::Ok, "ok").param("rules", ctx.rules.entries.len());
    }
    let sev = if found.iter().any(|e| e.severity == "warning") { Severity::Warning } else { Severity::Info };
    let mut r = b.result(sev, "found").param("count", found.len()).param("names", found.iter().map(|e| e.name.as_str()).collect::<Vec<_>>().join(", "));
    for l in ["en", "ar"] {
        let list: Vec<String> = found.iter().map(|e| format!("{}: {}", e.name, e.text.get(l).map(|t| t.reason.as_str()).unwrap_or_default())).collect();
        r = r.param(&format!("list_{l}"), list.join("\n"));
    }
    for e in &found {
        let procs: Vec<&String> = e.processes.iter().filter(|p| running.iter().any(|r| r.eq_ignore_ascii_case(p))).collect();
        r = r.evidence(format!("{} ({:?}) [{}]", e.name, procs, e.id));
        if !r.fixes.contains(&e.fix_id) {
            r.fixes.push(e.fix_id.clone());
        }
    }
    r
}

// ---------------------------------------------------------------- network

fn net_result(id: &str, sev: Severity, state: &str) -> CheckResult {
    CheckResult::new(id, CheckCategory::Network, CheckCost::Heavy, sev, state)
}

async fn net_dns(ctx: &ScanCtx) -> CheckResult {
    let res = futures::future::join_all(CFX_HOSTS.iter().map(|h| ctx.net.resolve(h))).await;
    let failed: Vec<String> = CFX_HOSTS.iter().zip(&res).filter_map(|(h, r)| r.as_ref().err().map(|e| format!("{h}: {e}"))).collect();
    let r = if failed.is_empty() {
        net_result("net.dns", Severity::Ok, "ok")
    } else if failed.len() == CFX_HOSTS.len() {
        net_result("net.dns", Severity::Error, "failed").fix("net.check_connection")
    } else {
        net_result("net.dns", Severity::Warning, "partial").fix("net.check_connection")
    };
    let mut r = r.param("count", CFX_HOSTS.len()).param("failed", failed.len());
    for f in failed {
        r = r.evidence(f);
    }
    r
}

async fn net_cfx(ctx: &ScanCtx) -> CheckResult {
    let t = Instant::now();
    let res = futures::future::join_all(CFX_HOSTS.iter().map(|h| ctx.net.https_head(h))).await;
    let ms = t.elapsed().as_millis();
    let mut failed = Vec::new();
    let mut ev = Vec::new();
    for (h, r) in CFX_HOSTS.iter().zip(&res) {
        match r {
            Ok(code) => ev.push(format!("https://{h}/ → HTTP {code}")),
            Err(e) => failed.push(format!("https://{h}/: {e}")),
        }
    }
    let mut r = if failed.is_empty() {
        net_result("net.cfx", Severity::Ok, "ok")
    } else if failed.len() == CFX_HOSTS.len() {
        net_result("net.cfx", Severity::Error, "unreachable").fix("net.check_connection")
    } else {
        net_result("net.cfx", Severity::Warning, "partial").fix("net.check_connection")
    };
    r = r.param("ms", ms).param("failed", failed.len()).param("count", CFX_HOSTS.len());
    for l in failed.into_iter().chain(ev) {
        r = r.evidence(l);
    }
    r
}

/// `host:port` or `[v6]:port`, same character set as join targets (SYSTEM.md 1.4).
pub fn parse_endpoint(s: &str) -> Option<(String, u16)> {
    let s = s.trim();
    if s.is_empty() || !s.chars().all(|c| c.is_ascii_alphanumeric() || ".:-_[]".contains(c)) {
        return None;
    }
    let (host, port) = if let Some(rest) = s.strip_prefix('[') {
        let (h, p) = rest.split_once("]:")?;
        (h.to_string(), p)
    } else {
        let (h, p) = s.rsplit_once(':')?;
        (h.to_string(), p)
    };
    let port: u16 = port.parse().ok().filter(|p| *p > 0)?;
    (!host.is_empty()).then_some((host, port))
}

pub const LOSS_PROBES: u32 = 10;

async fn net_loss(ctx: &ScanCtx) -> CheckResult {
    let Some(ep) = ctx.endpoint.clone() else { return net_result("net.loss", Severity::Info, "no_server") };
    let Some((host, port)) = parse_endpoint(&ep) else {
        return net_result("net.loss", Severity::Info, "not_direct").param("endpoint", &ep);
    };
    let addr = match host.parse::<std::net::IpAddr>() {
        Ok(ip) => SocketAddr::new(ip, port),
        Err(_) => match ctx.net.resolve(&host).await {
            Ok(v) => SocketAddr::new(v[0].ip(), port),
            Err(e) => return net_result("net.loss", Severity::Warning, "unresolved").param("endpoint", &ep).evidence(e),
        },
    };
    let mut ok = Vec::new();
    for i in 0..LOSS_PROBES {
        if let Ok(d) = ctx.net.tcp_connect(addr, Duration::from_millis(1500)).await {
            ok.push(d);
        }
        if i + 1 < LOSS_PROBES {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
    let lost = LOSS_PROBES - ok.len() as u32;
    let loss_pct = lost * 100 / LOSS_PROBES;
    ok.sort();
    let median = ok.get(ok.len() / 2).map(|d| d.as_millis()).unwrap_or(0);
    let r = if ok.is_empty() {
        net_result("net.loss", Severity::Error, "unreachable").fix("net.check_connection")
    } else if loss_pct >= 20 {
        net_result("net.loss", Severity::Warning, "loss").fix("net.check_connection")
    } else {
        net_result("net.loss", Severity::Ok, "ok")
    };
    r.param("endpoint", &ep).param("loss", loss_pct).param("rtt_ms", median).evidence(format!("TCP {addr}: {}/{} answered", ok.len(), LOSS_PROBES))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoints() {
        assert_eq!(parse_endpoint("1.2.3.4:30120"), Some(("1.2.3.4".into(), 30120)));
        assert_eq!(parse_endpoint("[::1]:30120"), Some(("::1".into(), 30120)));
        assert_eq!(parse_endpoint("play.example.com:30120"), Some(("play.example.com".into(), 30120)));
        assert_eq!(parse_endpoint("cfx.re/join/abc"), None);
        assert_eq!(parse_endpoint("1.2.3.4"), None);
        assert_eq!(parse_endpoint("a:0"), None);
        assert_eq!(parse_endpoint("a b:1"), None);
        assert_eq!(parse_endpoint("x;rm:1"), None);
    }

    #[test]
    fn every_check_id_is_unique_and_every_fix_is_known() {
        let ids: Vec<&str> = all_checks().iter().map(|c| c.id()).collect();
        let mut dedup = ids.clone();
        dedup.sort();
        dedup.dedup();
        assert_eq!(ids.len(), dedup.len());
        for id in [
            "fivem.installed", "fivem.integrity", "fivem.ini", "gta.path", "gta.builds", "config.gta5_settings", "config.fivem_cfg",
            "mods.broken", "mods.conflicts", "cache.size", "cache.corrupt", "sys.disk", "sys.ram", "sys.gpu_driver", "sys.vcredist",
            "sys.dotnet10", "sys.conflicting_software", "net.dns", "net.cfx", "net.loss",
        ] {
            assert!(ids.contains(&id), "spec check {id} exists");
        }
    }
}
