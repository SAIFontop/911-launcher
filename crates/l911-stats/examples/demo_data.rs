//! Demo data for the stats screens, produced by the real pipeline: ~10 weeks of synthetic play
//! fed as core events through the recorder into a temporary `stats.db`, then every command's
//! answer written as JSON for the UI's browser mock (`ui/src/features/stats/demo.gen.json`).
//!
//! ```text
//! cargo run -p l911-stats --example demo_data -- ui/src/features/stats/demo.gen.json [--db <stats.db>]
//! ```
//! `--db` also keeps the seeded database (to look at the real app with demo data, pointed at a
//! scratch `%LOCALAPPDATA%`). Nothing here touches the user's real data.

use std::path::PathBuf;

use l911_core::events::{Confidence, CoreEvent, EndpointKind, ModChangeKind};
use l911_stats::db::Db;
use l911_stats::model::{Bucket, CrashImport, EventFilter, PageReq, StatsRange};
use l911_stats::service::StatsService;

const MIN: i64 = 60_000;
const H: i64 = 60 * MIN;
const DAY: i64 = 24 * H;
/// 2026-12-17 21:30 at UTC+3.
const NOW: i64 = 1_797_532_200_000;
const OFFSET: i64 = 3 * H;

/// Keys and names of the UI's mock servers (`ui/src/lib/mock/servers.ts`) so banners resolve.
const SERVERS: &[(&str, &str, u32)] = &[
    ("k7nq3x", "Nightfall City RP", 46),
    ("d2lmr8", "Desert Line Roleplay", 22),
    ("h9pt4c", "Harbor Patrol 911", 16),
    ("j8nd2w", "Najd Nights", 11),
    ("c4vl1z", "Crown Valley RP", 5),
];
const PROFILES: &[&str] = &["cinematic", "balanced", "performance"];

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) as f64) / (1u64 << 31) as f64
    }
    fn range(&mut self, a: i64, b: i64) -> i64 {
        a + (self.next() * (b - a) as f64) as i64
    }
    fn pick_server(&mut self) -> usize {
        let total: u32 = SERVERS.iter().map(|s| s.2).sum();
        let mut x = (self.next() * total as f64) as u32;
        for (i, s) in SERVERS.iter().enumerate() {
            if x < s.2 {
                return i;
            }
            x -= s.2;
        }
        0
    }
}

fn connect(i: usize, at: i64) -> CoreEvent {
    let (key, name, _) = SERVERS[i];
    CoreEvent::ServerConnected {
        endpoint: format!("cfx.re/join/{key}"),
        endpoint_kind: EndpointKind::CdnProxy,
        server_key: Some(key.into()),
        server_name: Some(name.into()),
        build: Some(3258),
        pure_level: Some(1),
        at,
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let out = PathBuf::from(args.next().expect("usage: demo_data <out.json> [--db <stats.db>]"));
    let keep_db = match (args.next().as_deref(), args.next()) {
        (Some("--db"), Some(p)) => Some(PathBuf::from(p)),
        _ => None,
    };
    let tmp = tempfile::tempdir().unwrap();
    let db_path = keep_db.clone().unwrap_or_else(|| tmp.path().join("stats.db"));
    let _ = std::fs::remove_file(&db_path);
    let svc = StatsService::new(Db::open(&db_path).unwrap(), tmp.path().join("exports"), Box::new(|| {}), NOW).unwrap().with_fixed_offset(OFFSET);
    let send = |e: CoreEvent, at: i64| svc.on_event(&e, at);

    // Crash history older than the stats section: imported from the crash section's list.
    let history: Vec<CrashImport> = (0..3)
        .map(|i| CrashImport {
            crash_id: format!("hist-{i}"),
            at: NOW - (80 + i * 3) * DAY,
            signature: Some("C0000005|GTA5.exe|0x1a2b40|3095".into()),
            server_key: Some(SERVERS[1].0.into()),
            server_name: Some(SERVERS[1].1.into()),
            build: Some(3095),
            profile_id: None,
            mods: vec![],
        })
        .collect();

    send(CoreEvent::ModChanged { mod_id: "m-handling".into(), kind: ModChangeKind::Installed, backup_id: None }, NOW - 75 * DAY);
    send(CoreEvent::ModChanged { mod_id: "m-visuals".into(), kind: ModChangeKind::Installed, backup_id: None }, NOW - 75 * DAY);

    let mut rng = Rng(911);
    let mut pid = 4000;
    let mut crash_n = 0;
    let first_day = NOW - 70 * DAY;
    for d in 0..70 {
        // Local midnight of the day.
        let midnight = first_day - (first_day + OFFSET).rem_euclid(DAY) + d * DAY;
        let weekend = matches!(((midnight + OFFSET) / DAY + 3).rem_euclid(7), 3 | 4); // Thu, Fri
        if rng.next() > if weekend { 0.92 } else { 0.62 } {
            continue;
        }
        if d == 30 {
            send(CoreEvent::ModChanged { mod_id: "m-sirens".into(), kind: ModChangeKind::Installed, backup_id: None }, midnight + 12 * H);
        }
        if d == 52 {
            // The siren pack kept crashing: removed, then a performance tweak.
            send(CoreEvent::ModChanged { mod_id: "m-sirens".into(), kind: ModChangeKind::Uninstalled, backup_id: None }, midnight + 12 * H);
            send(CoreEvent::TweakChanged { tweak_id: "win.power_plan".into(), applied: true, fps_before: Some(71.0), fps_after: Some(79.0) }, midnight + 12 * H);
        }
        let runs = if weekend && rng.next() > 0.5 { 2 } else { 1 };
        let mut t = midnight + rng.range(19 * 60, 22 * 60) * MIN;
        for _ in 0..runs {
            let profile = PROFILES[(rng.next() * PROFILES.len() as f64) as usize % PROFILES.len()];
            send(CoreEvent::ProfileActivated { profile_id: profile.into() }, t - 2 * MIN);
            send(CoreEvent::JoinRequested { target: "cfx.re/join/demo".into() }, t - MIN);
            pid += 1;
            send(CoreEvent::GameStarted { pid, build: Some(3258), at: t }, t);
            let mut server = rng.pick_server();
            let mut at = t + rng.range(1, 3) * MIN;
            send(connect(server, at), at);
            let len = rng.range(35, if weekend { 260 } else { 170 }) * MIN;
            let end = t + len;
            // Some evenings hop to a second server.
            let mut hop = (rng.next() > 0.82).then(|| t + len / 2);
            let base_fps = match profile {
                "performance" => 104.0,
                "balanced" => 86.0,
                _ => 68.0,
            } + if d >= 52 { 9.0 } else { 0.0 }
                + d as f64 * 0.05;
            let sirens = (30..52).contains(&d);
            let crash_at = (sirens && server == 1 && rng.next() > 0.35 || rng.next() > 0.97).then(|| t + len * 3 / 4);
            while at < end {
                if let Some(h) = hop.filter(|h| *h <= at) {
                    hop = None;
                    server = (server + 1 + (rng.next() * 3.0) as usize) % SERVERS.len();
                    send(connect(server, h), h);
                }
                if let Some(c) = crash_at.filter(|c| *c <= at) {
                    crash_n += 1;
                    send(
                        CoreEvent::CrashDetected {
                            crash_id: format!("demo-{crash_n}"),
                            signature: if sirens { "C0000005|sirens.dll|0x3f20|3258".into() } else { "C0000005|nvwgf2umx.dll|0x88a0|3258".into() },
                            module: Some(if sirens { "sirens.dll" } else { "nvwgf2umx.dll" }.into()),
                            summary: "Access violation".into(),
                            confidence: Confidence::Likely,
                            at: c,
                        },
                        c,
                    );
                    break;
                }
                let fps = (base_fps + (rng.next() - 0.5) * 18.0) as f32;
                // Each server has its own latency; a little jitter per minute (no rng: keeps the data stable).
                let ping = Some(28 + server as u32 * 17 + (at / MIN).rem_euclid(9) as u32);
                send(CoreEvent::PerfSample { fps, low1: fps * 0.62, frametime_ms: 1000.0 / fps, gpu_temp: Some(71.0), cpu_temp: Some(78.0), vram_mb: Some(6900), vram_total_mb: Some(8188), ram_mb: Some(11200), ping_ms: ping, at }, at);
                at += MIN;
            }
            let exit = crash_at.map_or(end, |c| c + 4_000);
            send(CoreEvent::GameExited { pid, exit_code: Some(if crash_at.is_some() { -1073741819 } else { 0 }), duration_s: ((exit - t) / 1000) as u64, at: exit }, exit);
            t = exit + rng.range(20, 90) * MIN;
        }
    }
    // Playing right now.
    pid += 1;
    let t = NOW - 48 * MIN;
    send(CoreEvent::ProfileActivated { profile_id: "cinematic".into() }, t - MIN);
    send(CoreEvent::GameStarted { pid, build: Some(3258), at: t }, t);
    send(connect(0, t + 2 * MIN), t + 2 * MIN);
    for i in 3..48 {
        let at = t + i * MIN;
        let fps = 80.0 + (i % 7) as f32;
        send(CoreEvent::PerfSample { fps, low1: fps * 0.64, frametime_ms: 1000.0 / fps, gpu_temp: Some(70.0), cpu_temp: Some(76.0), vram_mb: Some(6800), vram_total_mb: Some(8188), ram_mb: Some(11000), ping_ms: Some(41), at }, at);
    }
    let import = svc.import_crashes(&history, NOW).unwrap();

    let ranges = [StatsRange::Week, StatsRange::Month, StatsRange::Quarter, StatsRange::Year, StatsRange::All];
    let mut by_range = serde_json::Map::new();
    for r in ranges {
        let bucket = match r {
            StatsRange::Week | StatsRange::Month | StatsRange::Quarter => Bucket::Day,
            _ => Bucket::Week,
        };
        let mut sessions = svc.sessions(r, NOW).unwrap();
        sessions.truncate(80);
        let key = serde_json::to_value(r).unwrap().as_str().unwrap().to_string();
        by_range.insert(
            key,
            serde_json::json!({
                "summary": svc.summary(r, NOW).unwrap(),
                "sessions": sessions,
                "by_server": svc.by_server(r, NOW).unwrap(),
                "by_period": { "day": svc.by_period(r, Bucket::Day, NOW).unwrap(), "week": svc.by_period(r, Bucket::Week, NOW).unwrap(), "default": bucket },
                "by_build": svc.by_build(r, NOW).unwrap(),
                "crashes_breakdown": svc.crashes_breakdown(r, NOW).unwrap(),
                "perf_trend": svc.perf_trend(r, NOW).unwrap(),
            }),
        );
    }
    let events = svc.events(&EventFilter::default(), PageReq { offset: 0, limit: 200 }).unwrap();
    let doc = serde_json::json!({
        "_note": "@generated by `cargo run -p l911-stats --example demo_data` — synthetic demo data through the real recorder.",
        "now": NOW,
        "status": svc.status(NOW).unwrap(),
        "ranges": by_range,
        "events": events,
        "import": import,
    });
    std::fs::write(&out, serde_json::to_string(&doc).unwrap() + "\n").unwrap();
    let st = svc.status(NOW).unwrap();
    println!("{} sessions, {} events, {} crashes ({} imported) -> {}", st.sessions, st.events, st.crashes, st.imported_crashes, out.display());
}
