//! SYSTEM.md 2.7 tests: aggregates (per day/week, per server, per build, crashes breakdown,
//! streak, summary) on known data, and the service end to end (export, events, clear).

use l911_stats::aggregate::{self, bucket_start, SummaryInput};
use l911_stats::db::Db;
use l911_stats::model::{Bucket, CrashRecord, EndReason, ExportFormat, Factor, Session, StatsRange, Window, DAY_MS};
use l911_stats::service::StatsService;

const H: i64 = 3_600_000;
/// 2026-12-07 00:00 UTC, a Monday.
const MONDAY: i64 = 1_796_601_600_000;
const UTC3: i64 = 3 * H;

fn session(id: i64, start: i64, mins: i64, server: Option<&str>, fps: Option<f32>, crashed: bool) -> Session {
    Session {
        id,
        game_id: id,
        started_at: start,
        ended_at: Some(start + mins * 60_000),
        duration_s: mins * 60,
        server_key: server.map(String::from),
        server_name: server.map(|s| format!("{s} name")),
        endpoint: server.map(|s| format!("{s}:30120")),
        profile_id: Some(if id % 2 == 0 { "cinematic" } else { "competitive" }.into()),
        build: Some(if id < 4 { 3095 } else { 3258 }),
        avg_fps: fps,
        low1: fps.map(|f| f / 2.0),
        avg_ping: None,
        crashed,
        end_reason: Some(if crashed { EndReason::Crash } else { EndReason::Exit }),
        mods: if id % 3 == 0 { vec!["cars".into()] } else { vec![] },
    }
}

fn crash_of(s: &Session, id: &str) -> CrashRecord {
    CrashRecord {
        crash_id: id.into(),
        at: s.ended_at.unwrap() - 1000,
        session_id: Some(s.id),
        server_key: s.server_key.clone(),
        server_name: s.server_name.clone(),
        profile_id: s.profile_id.clone(),
        build: s.build,
        mods: s.mods.clone(),
        signature: None,
        source: "live".into(),
    }
}

#[test]
fn monday_constant_is_a_monday() {
    assert_eq!(MONDAY % DAY_MS, 0);
    assert_eq!((MONDAY / DAY_MS + 3).rem_euclid(7), 0);
}

#[test]
fn day_and_week_buckets_follow_local_midnight() {
    let tz = |_| UTC3;
    // 22:30 UTC Monday = 01:30 local Tuesday.
    let t = MONDAY + 22 * H + 30 * 60_000;
    assert_eq!(bucket_start(t, Bucket::Day, &tz), MONDAY + DAY_MS - UTC3);
    // Sunday 23:00 local is still the week that started on the previous Monday.
    let sunday_late = MONDAY + 6 * DAY_MS + 20 * H; // 23:00 local
    assert_eq!(bucket_start(sunday_late, Bucket::Week, &tz), MONDAY - UTC3);
    assert_eq!(bucket_start(sunday_late + 2 * H, Bucket::Week, &tz), MONDAY + 7 * DAY_MS - UTC3);
}

#[test]
fn per_day_splits_sessions_across_midnight() {
    let tz = |_| UTC3;
    let local_mid = MONDAY + DAY_MS - UTC3; // Tuesday 00:00 local
    let sessions = vec![
        session(1, local_mid - 30 * 60_000, 90, Some("a"), Some(100.0), false), // 30 min Monday, 60 min Tuesday
        session(2, local_mid + 5 * H, 60, Some("b"), Some(40.0), true),
    ];
    let crashes = vec![crash_of(&sessions[1], "c")];
    let now = local_mid + 2 * DAY_MS - H; // Wednesday 23:00 local
    let w = Window { since: Some(local_mid - DAY_MS), until: now };
    let p = aggregate::by_period(&sessions, &crashes, &w, now, Bucket::Day, &tz);
    assert_eq!(p.points.len(), 3);
    let starts: Vec<i64> = p.points.iter().map(|p| p.start).collect();
    assert_eq!(starts, [local_mid - DAY_MS, local_mid, local_mid + DAY_MS]);
    assert_eq!(p.points.iter().map(|p| p.play_s).collect::<Vec<_>>(), [1800, 7200, 0]);
    assert_eq!(p.points.iter().map(|p| p.sessions).collect::<Vec<_>>(), [1, 1, 0]);
    assert_eq!(p.points.iter().map(|p| p.crashes).collect::<Vec<_>>(), [0, 1, 0]);
    // Tuesday: 60 min at 100 + 60 min at 40.
    assert!((p.points[1].avg_fps.unwrap() - 70.0).abs() < 0.01);
    assert_eq!(p.points[2].avg_fps, None);

    let wk = aggregate::by_period(&sessions, &crashes, &w, now, Bucket::Week, &tz);
    assert_eq!(wk.points.len(), 1);
    assert_eq!((wk.points[0].start, wk.points[0].play_s, wk.points[0].sessions), (MONDAY - UTC3, 9000, 2));
}

#[test]
fn window_clips_sessions_that_started_before_it() {
    let now = MONDAY + 10 * DAY_MS;
    let w = StatsRange::Week.window(now);
    let since = w.since.unwrap();
    let sessions = vec![session(1, since - H, 120, Some("a"), None, false)];
    let a = aggregate::by_server(&sessions, &[], &w, now);
    assert_eq!(a[0].play_s, 3600);
    let p = aggregate::by_period(&sessions, &[], &w, now, Bucket::Day, &|_| 0);
    assert_eq!(p.points.iter().map(|p| p.play_s).sum::<i64>(), 3600);
    assert_eq!(p.points.iter().map(|p| p.sessions).sum::<u32>(), 0, "started before the window");
}

#[test]
fn per_server_and_per_build() {
    let now = MONDAY + 7 * DAY_MS;
    let w = Window::all(now);
    let sessions = vec![
        session(1, MONDAY, 60, Some("a"), Some(90.0), false),
        session(2, MONDAY + DAY_MS, 180, Some("b"), Some(60.0), true),
        session(3, MONDAY + 2 * DAY_MS, 120, Some("a"), Some(60.0), false),
        session(4, MONDAY + 3 * DAY_MS, 40, None, None, false),
    ];
    let crashes = vec![crash_of(&sessions[1], "c1")];
    let s = aggregate::by_server(&sessions, &crashes, &w, now);
    assert_eq!(s.iter().map(|a| a.server_key.as_deref()).collect::<Vec<_>>(), [Some("a"), Some("b"), None]);
    assert_eq!((s[0].play_s, s[0].sessions, s[0].crashes), (10_800, 2, 0));
    assert!((s[0].avg_fps.unwrap() - 70.0).abs() < 0.01, "weighted by time: (60*90+120*60)/180");
    assert_eq!(s[0].server_name.as_deref(), Some("a name"));
    assert_eq!(s[1].crashes, 1);
    assert!((s.iter().map(|a| a.share).sum::<f32>() - 1.0).abs() < 1e-5);
    assert_eq!(s[0].last_played, MONDAY + 2 * DAY_MS + 120 * 60_000);

    let b = aggregate::by_build(&sessions, &crashes, &w, now);
    assert_eq!(b.iter().map(|b| b.build).collect::<Vec<_>>(), [Some(3095), Some(3258)]);
    assert_eq!((b[0].play_s, b[0].sessions, b[0].crashes), (21_600, 3, 1));
    assert_eq!((b[1].play_s, b[1].avg_fps), (2_400, None));
}

#[test]
fn crashes_breakdown_rates() {
    let sessions: Vec<Session> = (1..=6).map(|i| session(i, MONDAY + i * H * 3, 60, Some(if i <= 4 { "a" } else { "b" }), None, i == 3 || i == 5 || i == 6)).collect();
    let crashes: Vec<CrashRecord> = sessions.iter().filter(|s| s.crashed).enumerate().map(|(n, s)| crash_of(s, &format!("c{n}"))).collect();
    let b = aggregate::crashes_breakdown(&sessions, &crashes);
    assert_eq!((b.total, b.in_sessions), (3, 3));
    let srv: Vec<(&str, u32, u32)> = b.by_server.iter().map(|r| (r.value.as_str(), r.crashes, r.sessions)).collect();
    assert_eq!(srv, [("b", 2, 2), ("a", 1, 4)]);
    assert_eq!(b.by_server[0].rate, 1.0);
    assert_eq!(b.by_server[1].rate, 0.25);
    assert_eq!(b.by_server[0].label.as_deref(), Some("b name"));
    assert!(b.by_server.iter().all(|r| r.factor == Factor::Server));
    // ids 3 and 5 are "competitive" (odd), 6 is "cinematic".
    assert_eq!(b.by_profile.iter().map(|r| (r.value.as_str(), r.crashes, r.sessions)).collect::<Vec<_>>(), [("competitive", 2, 3), ("cinematic", 1, 3)]);
    // "cars" on ids 3 and 6, both crashed.
    assert_eq!(b.by_mod.iter().map(|r| (r.value.as_str(), r.crashes, r.sessions, r.rate)).collect::<Vec<_>>(), [("cars", 2, 2, 1.0)]);
    assert_eq!(b.by_build.iter().map(|r| (r.value.as_str(), r.crashes)).collect::<Vec<_>>(), [("3258", 2), ("3095", 1)]);
}

#[test]
fn streak_counts_sessions_since_the_last_crash() {
    let now = MONDAY + 30 * DAY_MS;
    let mk = |flags: &[bool]| -> Vec<Session> { flags.iter().enumerate().map(|(i, c)| session(i as i64 + 1, MONDAY + i as i64 * DAY_MS, 60, Some("a"), None, *c)).collect() };
    let s = mk(&[false, false, false, true, false, false]);
    let crashes = vec![crash_of(&s[3], "c")];
    let st = aggregate::streak(&s, &crashes, now);
    assert_eq!((st.sessions, st.play_s, st.best), (2, 7200, 3));
    assert_eq!(st.last_crash_at, Some(crashes[0].at));
    assert_eq!(st.recent, [false, false, false, true, false, false]);

    // A crash outside any session (imported history) also ends the run.
    let mut loose = crash_of(&s[5], "loose");
    loose.session_id = None;
    loose.at = s[4].started_at + 2 * H;
    let st = aggregate::streak(&s, &[crashes[0].clone(), loose], now);
    assert_eq!((st.sessions, st.best), (1, 3));

    let clean = mk(&[false; 30]);
    let st = aggregate::streak(&clean, &[], now);
    assert_eq!((st.sessions, st.best, st.last_crash_at, st.recent.len()), (30, 30, None, aggregate::STREAK_RECENT));
    assert_eq!(aggregate::streak(&[], &[], now).sessions, 0);
}

#[test]
fn summary_compares_with_the_previous_window() {
    let now = MONDAY + 14 * DAY_MS;
    let range = StatsRange::Week;
    let this_week: Vec<Session> = vec![session(10, now - 2 * DAY_MS, 120, Some("a"), Some(80.0), false), session(11, now - DAY_MS, 60, Some("b"), Some(50.0), true)];
    let last_week: Vec<Session> = vec![session(5, now - 9 * DAY_MS, 60, Some("a"), Some(100.0), false)];
    let crashes = vec![crash_of(&this_week[1], "c")];
    let all: Vec<Session> = last_week.iter().chain(this_week.iter()).cloned().collect();
    let s = aggregate::summary(SummaryInput {
        range,
        now,
        sessions: &this_week,
        prev_sessions: &last_week,
        crashes: &crashes,
        all_sessions: &all,
        all_crashes: &crashes,
        live: None,
    });
    assert_eq!((s.play_s, s.prev_play_s, s.sessions, s.prev_sessions), (10_800, Some(3600), 2, Some(1)));
    assert_eq!((s.game_runs, s.servers, s.crashes, s.longest_s, s.avg_session_s), (2, 2, 1, 7200, 5400));
    assert!((s.avg_fps.unwrap() - 70.0).abs() < 0.01);
    assert_eq!(s.prev_avg_fps, Some(100.0));
    assert_eq!(s.top_server.unwrap().server_key.as_deref(), Some("a"));
    assert_eq!(s.streak.sessions, 0, "the last session crashed");
    assert_eq!(s.first_at, Some(now - 2 * DAY_MS));
}

#[test]
fn service_end_to_end_export_and_clear() {
    use l911_core::events::{CoreEvent, EndpointKind};
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("stats.db")).unwrap();
    let changes = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
    let c2 = changes.clone();
    let now = MONDAY + 3 * DAY_MS;
    let svc = StatsService::new(db, dir.path().join("exports"), Box::new(move || {
        c2.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }), now)
    .unwrap()
    .with_fixed_offset(UTC3);
    let t = MONDAY + DAY_MS;
    for (e, at) in [
        (CoreEvent::GameStarted { pid: 1, build: Some(3258), at: t }, t),
        (
            CoreEvent::ServerConnected {
                endpoint: "1.2.3.4:30120".into(),
                endpoint_kind: EndpointKind::Direct,
                server_key: Some("k".into()),
                server_name: Some("مدينة, RP".into()),
                build: None,
                pure_level: None,
                at: t + 60_000,
            },
            t + 60_000,
        ),
        (CoreEvent::PerfSample { fps: 88.0, low1: 50.0, frametime_ms: 11.0, gpu_temp: None, cpu_temp: None, vram_mb: None, vram_total_mb: None, ram_mb: None, ping_ms: Some(60), at: t + 120_000 }, t + 120_000),
        (CoreEvent::GameExited { pid: 1, exit_code: Some(0), duration_s: 3600, at: t + H }, t + H),
    ] {
        svc.on_event(&e, at);
    }
    assert_eq!(changes.load(std::sync::atomic::Ordering::Relaxed), 3, "start, server attached, exit");
    let st = svc.status(now).unwrap();
    assert_eq!((st.sessions, st.events, st.crashes, st.live.is_none()), (1, 3, 0, true));
    let sum = svc.summary(StatsRange::Week, now).unwrap();
    assert_eq!((sum.play_s, sum.sessions, sum.avg_fps), (3600, 1, Some(88.0)));
    let days = svc.by_period(StatsRange::Week, Bucket::Day, now).unwrap();
    assert_eq!(days.points.iter().map(|p| p.play_s).sum::<i64>(), 3600);

    let (csv, n) = svc.export_bytes(ExportFormat::Csv, StatsRange::All, now).unwrap();
    let csv = String::from_utf8(csv).unwrap();
    assert_eq!(n, 1);
    assert_eq!(csv.lines().count(), 2);
    assert!(csv.contains("\"مدينة, RP\""));
    let (json, _) = svc.export_bytes(ExportFormat::Json, StatsRange::All, now).unwrap();
    let v: serde_json::Value = serde_json::from_slice(&json).unwrap();
    assert_eq!(v["sessions"][0]["server_key"], "k");
    assert_eq!(v["summary"]["play_s"], 3600);
    let file = svc.export(ExportFormat::Json, StatsRange::All, now).unwrap();
    assert!(std::path::Path::new(&file.path).is_file());
    assert!(file.path.starts_with(&*dir.path().join("exports").to_string_lossy()));

    let r = svc.clear(now).unwrap();
    assert_eq!((r.sessions, r.events), (1, 3));
    let st = svc.status(now).unwrap();
    assert_eq!((st.sessions, st.events, st.crashes), (0, 0, 0));
    assert_eq!(svc.summary(StatsRange::All, now).unwrap().play_s, 0);
}
