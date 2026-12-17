//! SYSTEM.md 2.7 tests: session reconstruction from event sequences, including a crash
//! mid-session and a launcher restart mid-session.

use l911_core::events::{Confidence, CoreEvent, EndpointKind, ModChangeKind};
use l911_stats::db::Db;
use l911_stats::model::{ConnectionImport, CrashImport, EndReason, EventFilter, PageReq, Session, Window};
use l911_stats::recorder::{Recorder, FLUSH_EVERY};

const MIN: i64 = 60_000;
const T0: i64 = 1_765_000_000_000;

fn started(pid: u32, at: i64) -> CoreEvent {
    CoreEvent::GameStarted { pid, build: Some(3258), at }
}
fn exited(pid: u32, at: i64) -> CoreEvent {
    CoreEvent::GameExited { pid, exit_code: Some(0), duration_s: 0, at }
}
fn connected(key: &str, at: i64) -> CoreEvent {
    CoreEvent::ServerConnected {
        endpoint: format!("{key}.example:30120"),
        endpoint_kind: EndpointKind::Direct,
        server_key: Some(key.into()),
        server_name: Some(format!("{} RP", key.to_uppercase())),
        build: Some(3258),
        pure_level: Some(1),
        at,
    }
}
fn disconnected(key: &str, at: i64) -> CoreEvent {
    CoreEvent::ServerDisconnected { endpoint: format!("{key}.example:30120"), reason: None, at }
}
fn perf(fps: f32, at: i64) -> CoreEvent {
    CoreEvent::PerfSample { fps, low1: fps * 0.6, frametime_ms: 1000.0 / fps, gpu_temp: None, cpu_temp: None, vram_mb: Some(5000), vram_total_mb: Some(8188), ram_mb: None, ping_ms: Some(40), at }
}
fn crash(id: &str, at: i64) -> CoreEvent {
    CoreEvent::CrashDetected { crash_id: id.into(), signature: "C0000005|gta5.exe|0x10|3258".into(), module: None, summary: "x".into(), confidence: Confidence::Likely, at }
}

/// Feeds events in order; `now` = the event's own time (or the last one for timeless events).
fn feed(rec: &mut Recorder, db: &Db, events: &[CoreEvent]) {
    let mut now = T0;
    for e in events {
        if let Some(at) = l911_stats::recorder::event_at(e) {
            now = at;
        }
        rec.apply(db, e, now).unwrap();
    }
}

fn all(db: &Db, now: i64) -> Vec<Session> {
    db.sessions_in(Window::all(now), now).unwrap()
}

#[test]
fn simple_session_with_perf_and_event_log() {
    let db = Db::open_in_memory().unwrap();
    let mut rec = Recorder::default();
    let mut evs = vec![CoreEvent::JoinRequested { target: "cfx.re/join/abc".into() }, started(10, T0), connected("abc", T0 + MIN)];
    for i in 0..90 {
        evs.push(perf(if i < 45 { 100.0 } else { 60.0 }, T0 + 2 * MIN + i * 1000));
    }
    evs.push(exited(10, T0 + 62 * MIN));
    feed(&mut rec, &db, &evs);

    let s = all(&db, T0 + 100 * MIN);
    assert_eq!(s.len(), 1);
    let s = &s[0];
    assert_eq!(s.started_at, T0, "the session starts with the game, loading counts");
    assert_eq!(s.ended_at, Some(T0 + 62 * MIN));
    assert_eq!(s.duration_s, 62 * 60);
    assert_eq!(s.server_key.as_deref(), Some("abc"));
    assert_eq!(s.server_name.as_deref(), Some("ABC RP"));
    assert_eq!(s.build, Some(3258));
    assert!((s.avg_fps.unwrap() - 80.0).abs() < 0.01, "{:?}", s.avg_fps);
    assert!((s.low1.unwrap() - 48.0).abs() < 0.01);
    assert_eq!(s.avg_ping, Some(40.0), "PerfSample.ping_ms (servers measures it, perf carries it)");
    assert_eq!((s.crashed, s.end_reason), (false, Some(EndReason::Exit)));
    assert!(rec.live_session().is_none());

    // Every event except PerfSample is in the log.
    let log = db.events(&EventFilter::default(), PageReq { offset: 0, limit: 500 }).unwrap();
    let kinds: Vec<&str> = log.rows.iter().rev().map(|r| r.kind.as_str()).collect();
    assert_eq!(kinds, ["JoinRequested", "GameStarted", "ServerConnected", "GameExited"]);
    assert!(log.rows.iter().any(|r| r.payload_json.contains("\"server_key\":\"abc\"")));
}

#[test]
fn connection_seen_just_before_game_started_is_attached() {
    let db = Db::open_in_memory().unwrap();
    let mut rec = Recorder::default();
    feed(&mut rec, &db, &[connected("abc", T0 - 500), started(10, T0), exited(10, T0 + 10 * MIN)]);
    let s = all(&db, T0 + 20 * MIN);
    assert_eq!(s.len(), 1);
    assert_eq!(s[0].server_key.as_deref(), Some("abc"));
}

#[test]
fn second_server_in_the_same_game_splits_the_session() {
    let db = Db::open_in_memory().unwrap();
    let mut rec = Recorder::default();
    feed(
        &mut rec,
        &db,
        &[
            started(10, T0),
            connected("aaa", T0 + MIN),
            perf(100.0, T0 + 2 * MIN),
            connected("aaa", T0 + 20 * MIN), // reconnect to the same server: no split
            connected("bbb", T0 + 30 * MIN),
            perf(50.0, T0 + 31 * MIN),
            exited(10, T0 + 50 * MIN),
        ],
    );
    let s = all(&db, T0 + 60 * MIN);
    assert_eq!(s.len(), 2);
    assert_eq!(s[0].game_id, s[1].game_id);
    assert_eq!(s[0].game_id, s[0].id);
    assert_eq!((s[0].server_key.as_deref(), s[0].started_at, s[0].ended_at), (Some("aaa"), T0, Some(T0 + 30 * MIN)));
    assert_eq!(s[0].end_reason, Some(EndReason::ServerChange));
    assert_eq!(s[0].avg_fps, Some(100.0));
    assert_eq!((s[1].server_key.as_deref(), s[1].started_at, s[1].ended_at), (Some("bbb"), T0 + 30 * MIN, Some(T0 + 50 * MIN)));
    assert_eq!((s[1].avg_fps, s[1].end_reason), (Some(50.0), Some(EndReason::Exit)));
    assert_eq!(s[0].duration_s + s[1].duration_s, 50 * 60, "no time lost or counted twice");
}

#[test]
fn disconnect_then_quick_exit_folds_the_menu_tail_back() {
    let db = Db::open_in_memory().unwrap();
    let mut rec = Recorder::default();
    feed(&mut rec, &db, &[started(10, T0), connected("aaa", T0 + MIN), disconnected("aaa", T0 + 40 * MIN), exited(10, T0 + 40 * MIN + 20_000)]);
    let s = all(&db, T0 + 60 * MIN);
    assert_eq!(s.len(), 1, "{s:#?}");
    assert_eq!(s[0].ended_at, Some(T0 + 40 * MIN + 20_000));
    assert_eq!(s[0].end_reason, Some(EndReason::Exit));
}

#[test]
fn long_menu_time_after_leaving_is_its_own_session() {
    let db = Db::open_in_memory().unwrap();
    let mut rec = Recorder::default();
    feed(&mut rec, &db, &[started(10, T0), connected("aaa", T0 + MIN), disconnected("aaa", T0 + 40 * MIN), exited(10, T0 + 55 * MIN)]);
    let s = all(&db, T0 + 60 * MIN);
    assert_eq!(s.len(), 2);
    assert_eq!(s[0].end_reason, Some(EndReason::Disconnect));
    assert_eq!((s[1].server_key.as_deref(), s[1].duration_s), (None, 15 * 60));

    // Leave, then join another server: the gap becomes part of joining it.
    let db = Db::open_in_memory().unwrap();
    let mut rec = Recorder::default();
    feed(&mut rec, &db, &[started(10, T0), connected("aaa", T0 + MIN), disconnected("aaa", T0 + 10 * MIN), connected("bbb", T0 + 12 * MIN), exited(10, T0 + 30 * MIN)]);
    let s = all(&db, T0 + 60 * MIN);
    assert_eq!(s.iter().map(|s| s.server_key.as_deref()).collect::<Vec<_>>(), [Some("aaa"), Some("bbb")]);
    assert_eq!(s[1].started_at, T0 + 10 * MIN);
}

#[test]
fn game_without_any_server() {
    let db = Db::open_in_memory().unwrap();
    let mut rec = Recorder::default();
    feed(&mut rec, &db, &[started(10, T0), exited(10, T0 + 5 * MIN)]);
    let s = all(&db, T0 + 60 * MIN);
    assert_eq!((s.len(), s[0].server_key.as_deref(), s[0].duration_s), (1, None, 300));
}

#[test]
fn crash_mid_session_marks_it_with_its_context() {
    let db = Db::open_in_memory().unwrap();
    let mut rec = Recorder::default();
    feed(
        &mut rec,
        &db,
        &[
            CoreEvent::ProfileActivated { profile_id: "cinematic".into() },
            CoreEvent::ModChanged { mod_id: "cars".into(), kind: ModChangeKind::Installed, backup_id: None },
            CoreEvent::ModChanged { mod_id: "sounds".into(), kind: ModChangeKind::Installed, backup_id: None },
            // Blocked by the server's pureLevel for this session only.
            CoreEvent::ModChanged { mod_id: "sounds".into(), kind: ModChangeKind::TemporarilyDisabled, backup_id: None },
            started(10, T0),
            connected("abc", T0 + MIN),
            perf(70.0, T0 + 2 * MIN),
            crash("c-1", T0 + 25 * MIN),
            exited(10, T0 + 25 * MIN + 3_000),
        ],
    );
    let s = all(&db, T0 + 60 * MIN);
    assert_eq!(s.len(), 1);
    assert!(s[0].crashed);
    assert_eq!(s[0].end_reason, Some(EndReason::Crash));
    assert_eq!(s[0].profile_id.as_deref(), Some("cinematic"));
    assert_eq!(s[0].mods, vec!["cars"]);
    let c = db.crash("c-1").unwrap().unwrap();
    assert_eq!(c.session_id, Some(s[0].id));
    assert_eq!((c.server_key.as_deref(), c.profile_id.as_deref(), c.build), (Some("abc"), Some("cinematic"), Some(3258)));
    assert_eq!((c.mods.clone(), c.source.as_str()), (vec!["cars".to_string()], "live"));
}

#[test]
fn crash_dump_finished_after_the_game_closed_still_counts() {
    let db = Db::open_in_memory().unwrap();
    let mut rec = Recorder::default();
    feed(&mut rec, &db, &[started(10, T0), connected("abc", T0 + MIN), exited(10, T0 + 30 * MIN), crash("c-2", T0 + 30 * MIN + 40_000)]);
    let s = all(&db, T0 + 60 * MIN);
    assert!(s[0].crashed);
    assert_eq!(s[0].end_reason, Some(EndReason::Crash));
    // Outside the grace period it is a crash without session.
    feed(&mut rec, &db, &[crash("c-3", T0 + 50 * MIN)]);
    assert_eq!(db.crash("c-3").unwrap().unwrap().session_id, None);
}

#[test]
fn crash_right_before_the_disconnect_goes_to_the_server_session() {
    // FiveM logs the dropped connection before the dump is finished: the crash time (dump header)
    // is earlier than the disconnect event.
    let db = Db::open_in_memory().unwrap();
    let mut rec = Recorder::default();
    feed(&mut rec, &db, &[started(10, T0), connected("abc", T0 + MIN), disconnected("abc", T0 + 30 * MIN), crash("c-4", T0 + 30 * MIN - 2_000), exited(10, T0 + 30 * MIN + 5_000)]);
    let s = all(&db, T0 + 60 * MIN);
    assert_eq!(s.len(), 1, "{s:#?}");
    assert!(s[0].crashed);
    assert_eq!(s[0].end_reason, Some(EndReason::Crash));
    assert_eq!(db.crash("c-4").unwrap().unwrap().server_key.as_deref(), Some("abc"));
}

#[test]
fn launcher_restart_while_the_game_keeps_running_resumes_the_session() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("stats.db");
    {
        let db = Db::open(&path).unwrap();
        let mut rec = Recorder::load(&db, T0).unwrap();
        let mut evs = vec![started(10, T0), connected("abc", T0 + MIN)];
        for i in 0..(FLUSH_EVERY as i64 * 2) {
            evs.push(perf(90.0, T0 + 2 * MIN + i * 1000));
        }
        feed(&mut rec, &db, &evs);
        rec.tick(&db, T0 + 20 * MIN).unwrap();
        // Launcher killed here: no GameExited.
    }
    let db = Db::open(&path).unwrap();
    let mut rec = Recorder::load(&db, T0 + 25 * MIN).unwrap();
    assert!(rec.is_recovering());
    // Core re-announces the running game with its real start time.
    let mut evs = vec![started(10, T0)];
    for i in 0..(FLUSH_EVERY as i64) {
        evs.push(perf(30.0, T0 + 26 * MIN + i * 1000));
    }
    evs.push(exited(10, T0 + 70 * MIN));
    feed(&mut rec, &db, &evs);
    assert!(!rec.is_recovering());

    let s = all(&db, T0 + 80 * MIN);
    assert_eq!(s.len(), 1, "one session across the restart: {s:#?}");
    assert_eq!((s[0].started_at, s[0].ended_at, s[0].end_reason), (T0, Some(T0 + 70 * MIN), Some(EndReason::Exit)));
    assert_eq!(s[0].server_key.as_deref(), Some("abc"));
    // 60 samples at 90 before the restart, 30 at 30 after: (60*90 + 30*30) / 90 = 70.
    assert!((s[0].avg_fps.unwrap() - 70.0).abs() < 0.01, "{:?}", s[0].avg_fps);
}

#[test]
fn launcher_restart_after_the_game_closed_ends_the_session_where_it_was_last_seen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("stats.db");
    {
        let db = Db::open(&path).unwrap();
        let mut rec = Recorder::default();
        feed(&mut rec, &db, &[started(10, T0), connected("abc", T0 + MIN)]);
        rec.tick(&db, T0 + 30 * MIN).unwrap();
        rec.tick(&db, T0 + 40 * MIN).unwrap();
    }
    let db = Db::open(&path).unwrap();
    let mut rec = Recorder::load(&db, T0 + 300 * MIN).unwrap();
    assert!(rec.is_recovering());
    assert!(rec.recover_check(&db, None).unwrap());
    let s = all(&db, T0 + 400 * MIN);
    assert_eq!(s.len(), 1);
    assert_eq!((s[0].ended_at, s[0].end_reason), (Some(T0 + 40 * MIN), Some(EndReason::Lost)));
    assert!(rec.live_session().is_none());

    // The crash section found the dump of that session while the launcher was away.
    let rep = rec
        .import_crashes(&db, &[CrashImport { crash_id: "h-1".into(), at: T0 + 41 * MIN, signature: None, server_key: None, server_name: None, build: Some(3258), profile_id: None, mods: vec![] }], T0 + 400 * MIN)
        .unwrap();
    assert_eq!((rep.added, rep.linked), (1, 1));
    let s = all(&db, T0 + 400 * MIN);
    assert!(s[0].crashed);
    assert_eq!(s[0].end_reason, Some(EndReason::Crash));
    assert_eq!(db.crash("h-1").unwrap().unwrap().server_key.as_deref(), Some("abc"), "context from the session");
}

#[test]
fn launcher_restart_and_a_different_game_process() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("stats.db");
    {
        let db = Db::open(&path).unwrap();
        let mut rec = Recorder::default();
        feed(&mut rec, &db, &[started(10, T0)]);
        rec.tick(&db, T0 + 10 * MIN).unwrap();
    }
    let db = Db::open(&path).unwrap();
    let mut rec = Recorder::load(&db, T0 + 60 * MIN).unwrap();
    feed(&mut rec, &db, &[started(22, T0 + 50 * MIN), exited(22, T0 + 70 * MIN)]);
    let s = all(&db, T0 + 80 * MIN);
    assert_eq!(s.len(), 2);
    assert_eq!((s[0].ended_at, s[0].end_reason), (Some(T0 + 10 * MIN), Some(EndReason::Lost)));
    assert_eq!((s[1].started_at, s[1].ended_at), (T0 + 50 * MIN, Some(T0 + 70 * MIN)));
    assert_ne!(s[0].game_id, s[1].game_id);
}

#[test]
fn restart_with_the_game_still_running_but_no_reannounce() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("stats.db");
    {
        let db = Db::open(&path).unwrap();
        let mut rec = Recorder::default();
        feed(&mut rec, &db, &[started(10, T0)]);
    }
    let db = Db::open(&path).unwrap();
    let mut rec = Recorder::load(&db, T0 + 5 * MIN).unwrap();
    assert!(!rec.recover_check(&db, Some(10)).unwrap(), "same pid still running: resume");
    assert!(!rec.is_recovering());
    assert!(rec.live_session().is_some());
}

#[test]
fn imports_are_idempotent_and_fill_live_crashes() {
    let db = Db::open_in_memory().unwrap();
    let mut rec = Recorder::default();
    feed(&mut rec, &db, &[crash("c-9", T0)]);
    let c = db.crash("c-9").unwrap().unwrap();
    assert_eq!((c.server_key, c.build), (None, None));
    let item = CrashImport { crash_id: "c-9".into(), at: T0, signature: None, server_key: Some("abc".into()), server_name: Some("ABC".into()), build: Some(3095), profile_id: None, mods: vec![] };
    let other = CrashImport { crash_id: "c-10".into(), at: T0 - 86_400_000, server_key: None, ..item.clone() };
    let r = rec.import_crashes(&db, &[item.clone(), other.clone()], T0).unwrap();
    assert_eq!((r.received, r.added, r.linked, r.updated), (2, 1, 0, 1));
    let c = db.crash("c-9").unwrap().unwrap();
    assert_eq!((c.server_key.as_deref(), c.build, c.source.as_str()), (Some("abc"), Some(3095), "live"));
    let r = rec.import_crashes(&db, &[item, other], T0).unwrap();
    assert_eq!((r.added, r.updated), (0, 0));
    assert_eq!(db.counts().unwrap().2, 2);
}

#[test]
fn clear_during_a_game_keeps_recording_from_now() {
    let db = Db::open_in_memory().unwrap();
    let mut rec = Recorder::default();
    feed(&mut rec, &db, &[started(10, T0), connected("abc", T0 + MIN), crash("c-1", T0 + 2 * MIN)]);
    db.clear().unwrap();
    rec.after_clear(&db, T0 + 10 * MIN).unwrap();
    let s = all(&db, T0 + 10 * MIN);
    assert_eq!(s.len(), 1);
    assert_eq!((s[0].started_at, s[0].server_key.as_deref(), s[0].crashed), (T0 + 10 * MIN, Some("abc"), false));
    feed(&mut rec, &db, &[exited(10, T0 + 20 * MIN)]);
    let s = all(&db, T0 + 30 * MIN);
    assert_eq!((s.len(), s[0].duration_s), (1, 600));
    assert_eq!(db.counts().unwrap().2, 0);
    // The crash section still lists c-1; importing it again must not bring cleared history back.
    let old = CrashImport { crash_id: "c-1".into(), at: T0 + 2 * MIN, signature: None, server_key: None, server_name: None, build: None, profile_id: None, mods: vec![] };
    let new = CrashImport { crash_id: "c-2".into(), at: T0 + 15 * MIN, ..old.clone() };
    let r = rec.import_crashes(&db, &[old, new], T0 + 30 * MIN).unwrap();
    assert_eq!((r.received, r.added, r.linked), (2, 1, 1));
    assert_eq!(db.counts().unwrap().2, 1);
}

fn perf_ping(at: i64, ping_ms: Option<u32>) -> CoreEvent {
    CoreEvent::PerfSample { fps: 90.0, low1: 60.0, frametime_ms: 11.1, gpu_temp: None, cpu_temp: None, vram_mb: None, vram_total_mb: None, ram_mb: None, ping_ms, at }
}

#[test]
fn ping_is_averaged_only_while_on_a_server() {
    let db = Db::open_in_memory().unwrap();
    let mut rec = Recorder::default();
    // Menu samples before the connect carry no server: their ping (if any) is not counted.
    let mut evs = vec![started(20, T0), perf_ping(T0 + 1000, Some(999)), connected("abc", T0 + MIN)];
    for (i, p) in [Some(30), None, Some(50), Some(40)].into_iter().enumerate() {
        evs.push(perf_ping(T0 + 2 * MIN + i as i64 * 1000, p));
    }
    evs.push(exited(20, T0 + 10 * MIN));
    feed(&mut rec, &db, &evs);
    let s = &all(&db, T0 + 20 * MIN)[0];
    assert_eq!(s.avg_ping, Some(40.0));
    assert!((s.avg_fps.unwrap() - 90.0).abs() < 0.01, "fps still counts every sample");
}

fn conn(at: i64, end: Option<i64>, key: &str, reason: &str) -> ConnectionImport {
    ConnectionImport {
        connected_at: at,
        disconnected_at: end,
        reason: Some(reason.into()),
        endpoint: Some(format!("{key}.example:30120")),
        server_key: Some(key.into()),
        server_name: Some(format!("{} RP", key.to_uppercase())),
        build: Some(3258),
    }
}

#[test]
fn connection_history_backfills_once_and_never_doubles_live_sessions() {
    let db = Db::open_in_memory().unwrap();
    let mut rec = Recorder::default();
    // One session recorded live.
    feed(&mut rec, &db, &[started(30, T0 + 100 * MIN), connected("live", T0 + 101 * MIN), exited(30, T0 + 130 * MIN)]);
    // A crash imported before the history: no session to link to yet.
    rec.import_crashes(&db, &[CrashImport { crash_id: "old".into(), at: T0 + 20 * MIN, signature: None, server_key: None, server_name: None, build: None, profile_id: None, mods: vec![] }], T0 + 200 * MIN).unwrap();

    let items = vec![
        conn(T0, Some(T0 + 30 * MIN), "old", "log_end"),
        conn(T0 + 40 * MIN, Some(T0 + 50 * MIN), "other", "Server shutting down."),
        // Same stay as the live session (servers recorded it too): skipped.
        conn(T0 + 101 * MIN, Some(T0 + 130 * MIN), "live", "game_exited"),
        // Still connected: left to the live recorder.
        conn(T0 + 150 * MIN, None, "now", "x"),
    ];
    let rep = rec.import_connections(&db, &items, T0 + 200 * MIN).unwrap();
    assert_eq!((rep.received, rep.added, rep.skipped, rep.crashes_linked), (4, 2, 2, 1));
    let s = all(&db, T0 + 200 * MIN);
    assert_eq!(s.len(), 3);
    assert_eq!((s[0].server_key.as_deref(), s[0].ended_at, s[0].end_reason), (Some("old"), Some(T0 + 30 * MIN), Some(EndReason::Crash)));
    assert!(s[0].crashed, "the crash imported earlier now belongs to the backfilled session");
    assert_eq!(s[1].end_reason, Some(EndReason::Disconnect));
    assert_eq!(db.crash("old").unwrap().unwrap().server_key.as_deref(), Some("old"));

    // Running it again adds nothing.
    let again = rec.import_connections(&db, &items, T0 + 300 * MIN).unwrap();
    assert_eq!((again.added, again.skipped), (0, 4));
    assert_eq!(all(&db, T0 + 300 * MIN).len(), 3);
}

#[test]
fn cleared_history_is_not_backfilled_again() {
    let db = Db::open_in_memory().unwrap();
    let mut rec = Recorder::default();
    rec.after_clear(&db, T0 + 60 * MIN).unwrap();
    let rep = rec.import_connections(&db, &[conn(T0, Some(T0 + 30 * MIN), "old", "log_end"), conn(T0 + 70 * MIN, Some(T0 + 80 * MIN), "new", "log_end")], T0 + 90 * MIN).unwrap();
    assert_eq!((rep.added, rep.skipped), (1, 1));
}
