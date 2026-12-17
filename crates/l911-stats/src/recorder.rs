//! Session reconstruction from bus events (SYSTEM.md 2.7).
//!
//! - A **game run** goes from `GameStarted` to `GameExited`.
//! - It is recorded as one or more **play sessions**, each attached to one server: the last
//!   `ServerConnected`. Joining another server in the same run closes the session and opens a new
//!   one (`server_change`); leaving a server opens a session without server (main menu) that is
//!   folded back into the previous one when the game closes less than a minute later.
//! - `PerfSample`s are averaged into the open session (flushed every 30 samples and on close);
//!   `ping_ms` only while the session has a server, with its own sample count.
//! - `CrashDetected` (and crashes imported from the crash section) mark the session that covers
//!   the crash time, with a 5-minute grace after the session's end (the dump is finished after
//!   the process is gone).
//! - **Launcher restart**: the open session stays in the db with `ended_at = NULL` and a
//!   `last_seen_at` heartbeat. On start it is restored as *recovered*: a `GameStarted` with the same
//!   pid (core re-announces a running game with its real start time) resumes it; if the game is
//!   gone, [`Recorder::recover_check`] closes it at `last_seen_at` with reason `lost`.
//! - Every event except `PerfSample` goes to `events_log`.

use std::collections::BTreeSet;

use l911_core::events::{CoreEvent, ModChangeKind};

use crate::db::{Db, DbResult, NewSession, PerfAcc, ServerRef};
use crate::model::{ConnectionImport, ConnectionImportReport, CrashImport, CrashRecord, EndReason, ImportReport, Session};

/// A crash may be written a little after the game process is gone.
pub const CRASH_GRACE_MS: i64 = 5 * 60_000;
/// A session without server shorter than this at the end of a run is folded into the previous one.
pub const SHORT_TAIL_MS: i64 = 60_000;
/// Perf averages are written to the db every this many samples (and on close / heartbeat).
pub const FLUSH_EVERY: u32 = 30;
/// `state` key: when the user last cleared stats (crash imports older than this are skipped).
pub const CLEARED_AT: &str = "cleared_at";

#[derive(Debug, Clone)]
struct Seg {
    id: i64,
    started_at: i64,
    server: Option<ServerRef>,
    acc: PerfAcc,
    unflushed: u32,
    last_seen: i64,
    crashed: bool,
}

#[derive(Debug, Clone)]
struct Run {
    game_id: i64,
    pid: Option<u32>,
    build: Option<u32>,
    seg: Seg,
    /// The session closed before `seg` in this run (target of a short-tail merge).
    prev_seg: Option<i64>,
    /// Restored after a launcher restart and not yet confirmed by the game watcher.
    recovered: bool,
}

/// State machine that turns bus events into rows of `stats.db`.
#[derive(Debug, Default)]
pub struct Recorder {
    run: Option<Run>,
    conn: Option<ServerRef>,
    profile: Option<String>,
    mods: BTreeSet<String>,
}

fn same_server(a: &ServerRef, b: &ServerRef) -> bool {
    match (&a.key, &b.key) {
        (Some(x), Some(y)) => x == y,
        _ => a.endpoint == b.endpoint,
    }
}

fn server_of(s: &Session) -> Option<ServerRef> {
    s.endpoint.as_ref().map(|e| ServerRef { endpoint: e.clone(), key: s.server_key.clone(), name: s.server_name.clone() })
}

/// Timestamp carried by the event, if it has one.
pub fn event_at(ev: &CoreEvent) -> Option<i64> {
    match ev {
        CoreEvent::GameStarted { at, .. }
        | CoreEvent::GameExited { at, .. }
        | CoreEvent::ServerConnected { at, .. }
        | CoreEvent::ServerDisconnected { at, .. }
        | CoreEvent::CrashDetected { at, .. }
        | CoreEvent::PerfSample { at, .. } => Some(*at),
        _ => None,
    }
}

fn running_avg(avg: Option<f32>, n: u32, x: f32) -> Option<f32> {
    if !x.is_finite() {
        return avg;
    }
    Some(match avg {
        Some(a) if n > 0 => ((a as f64 * n as f64 + x as f64) / (n as f64 + 1.0)) as f32,
        _ => x,
    })
}

impl Recorder {
    /// Restores active mods, profile and a session left open by a previous launcher run.
    pub fn load(db: &Db, now: i64) -> DbResult<Recorder> {
        let mut r = Recorder {
            mods: db.state_get::<BTreeSet<String>>("active_mods").unwrap_or_default(),
            profile: db.state_get::<String>("profile_id"),
            ..Default::default()
        };
        let mut open = db.open_sessions(now)?;
        let Some(last) = open.pop() else { return Ok(r) };
        // More than one open session can only come from a crash of the launcher in between.
        for s in open {
            db.session_close(s.session.id, s.last_seen_at.unwrap_or(s.session.started_at), EndReason::Lost)?;
        }
        let s = &last.session;
        let prev_seg = db
            .sessions_in(crate::model::Window { since: None, until: s.started_at }, now)?
            .into_iter()
            .rfind(|o| o.game_id == s.game_id && o.id != s.id)
            .map(|o| o.id);
        let seg = Seg {
            id: s.id,
            started_at: s.started_at,
            server: server_of(s),
            acc: PerfAcc { fps: s.avg_fps, low1: s.low1, perf_n: last.perf_n, ping: s.avg_ping, ping_n: last.ping_n },
            unflushed: 0,
            last_seen: last.last_seen_at.unwrap_or(s.started_at),
            crashed: s.crashed,
        };
        r.conn = seg.server.clone();
        r.run = Some(Run { game_id: s.game_id, pid: last.pid, build: s.build, seg, prev_seg, recovered: true });
        Ok(r)
    }

    /// Id of the session being played right now.
    pub fn live_session(&self) -> Option<i64> {
        self.run.as_ref().map(|r| r.seg.id)
    }

    /// Waiting for the game watcher to confirm a session restored after a restart.
    pub fn is_recovering(&self) -> bool {
        self.run.as_ref().is_some_and(|r| r.recovered)
    }

    /// Applies one bus event. Returns `true` when sessions or crashes changed (UI refresh).
    pub fn apply(&mut self, db: &Db, ev: &CoreEvent, now: i64) -> DbResult<bool> {
        if !matches!(ev, CoreEvent::PerfSample { .. }) {
            let payload = serde_json::to_value(ev).ok().and_then(|v| v.get("data").cloned()).unwrap_or(serde_json::Value::Null);
            db.insert_event(event_at(ev).unwrap_or(now), ev.kind(), &payload.to_string())?;
        }
        match ev {
            CoreEvent::GameStarted { pid, build, at } => self.game_started(db, *pid, *build, *at),
            CoreEvent::GameExited { at, .. } => self.game_exited(db, *at),
            CoreEvent::ServerConnected { endpoint, server_key, server_name, at, .. } => {
                let r = ServerRef { endpoint: endpoint.clone(), key: server_key.clone(), name: server_name.clone() };
                self.server_connected(db, r, *at)
            }
            CoreEvent::ServerDisconnected { at, .. } => self.server_disconnected(db, *at),
            CoreEvent::CrashDetected { crash_id, signature, at, .. } => {
                let rec = CrashImport {
                    crash_id: crash_id.clone(),
                    at: *at,
                    signature: Some(signature.clone()),
                    server_key: None,
                    server_name: None,
                    build: None,
                    profile_id: None,
                    mods: Vec::new(),
                };
                self.record_crash(db, &rec, "live", now).map(|_| true)
            }
            CoreEvent::PerfSample { fps, low1, ping_ms, at, .. } => {
                self.perf_sample(db, *fps, *low1, *ping_ms, *at)?;
                Ok(false)
            }
            CoreEvent::ProfileActivated { profile_id } => {
                self.profile = Some(profile_id.clone());
                db.state_set("profile_id", profile_id)?;
                Ok(false)
            }
            CoreEvent::ModChanged { mod_id, kind, .. } => {
                match kind {
                    ModChangeKind::Installed | ModChangeKind::Enabled | ModChangeKind::Updated | ModChangeKind::Restored => {
                        self.mods.insert(mod_id.clone());
                    }
                    // A mod the preflight disables for one session is not active in that session.
                    ModChangeKind::Uninstalled | ModChangeKind::Disabled | ModChangeKind::TemporarilyDisabled => {
                        self.mods.remove(mod_id);
                    }
                }
                db.state_set("active_mods", &self.mods)?;
                Ok(false)
            }
            _ => Ok(false),
        }
    }

    fn open_seg(&mut self, db: &Db, game_id: Option<i64>, started_at: i64, server: Option<ServerRef>, build: Option<u32>, pid: Option<u32>) -> DbResult<Seg> {
        let mods: Vec<String> = self.mods.iter().cloned().collect();
        let id = db.session_open(&NewSession {
            game_id,
            started_at,
            server: server.as_ref(),
            profile_id: self.profile.as_deref(),
            build,
            pid,
            mods: &mods,
        })?;
        Ok(Seg { id, started_at, server, acc: PerfAcc::default(), unflushed: 0, last_seen: started_at, crashed: false })
    }

    fn flush(db: &Db, seg: &mut Seg) -> DbResult<()> {
        db.session_flush(seg.id, &seg.acc, seg.last_seen)?;
        seg.unflushed = 0;
        Ok(())
    }

    fn game_started(&mut self, db: &Db, pid: u32, build: Option<u32>, at: i64) -> DbResult<bool> {
        if let Some(run) = self.run.as_mut() {
            if run.pid == Some(pid) {
                // Same process: either the watcher confirming a recovered session, or a repeat.
                let was = run.recovered;
                run.recovered = false;
                run.build = run.build.or(build);
                return Ok(was);
            }
        }
        // The previous run never got its GameExited.
        let stale = self.run.as_ref().map(|run| if run.recovered { (run.seg.last_seen, EndReason::Lost) } else { (at, EndReason::Exit) });
        if let Some((end, reason)) = stale {
            self.close_run(db, end, reason)?;
            self.conn = None;
        }
        let server = self.conn.clone();
        let seg = self.open_seg(db, None, at, server, build, Some(pid))?;
        self.run = Some(Run { game_id: seg.id, pid: Some(pid), build, seg, prev_seg: None, recovered: false });
        Ok(true)
    }

    fn game_exited(&mut self, db: &Db, at: i64) -> DbResult<bool> {
        self.conn = None;
        if self.run.is_none() {
            return Ok(false);
        }
        self.close_run(db, at, EndReason::Exit)?;
        Ok(true)
    }

    fn close_run(&mut self, db: &Db, end: i64, reason: EndReason) -> DbResult<()> {
        let Some(mut run) = self.run.take() else { return Ok(()) };
        let seg = &mut run.seg;
        let end = end.max(seg.started_at);
        seg.last_seen = seg.last_seen.max(end);
        Self::flush(db, seg)?;
        match run.prev_seg {
            Some(prev) if seg.server.is_none() && end - seg.started_at < SHORT_TAIL_MS => {
                let prev_crashed = db.session(prev, end)?.is_some_and(|p| p.session.crashed);
                let reason = if seg.crashed || prev_crashed { EndReason::Crash } else { reason };
                db.session_merge_into(seg.id, prev, end, reason)
            }
            _ => db.session_close(seg.id, end, if seg.crashed { EndReason::Crash } else { reason }),
        }
    }

    /// Ends the open session at `at` and starts the next one of the same run.
    fn split(&mut self, db: &Db, at: i64, reason: EndReason, server: Option<ServerRef>) -> DbResult<()> {
        let Some(mut run) = self.run.take() else { return Ok(()) };
        let at = at.max(run.seg.started_at);
        run.seg.last_seen = run.seg.last_seen.max(at);
        Self::flush(db, &mut run.seg)?;
        db.session_close(run.seg.id, at, reason)?;
        let prev = run.seg.id;
        let seg = self.open_seg(db, Some(run.game_id), at, server, run.build, run.pid)?;
        self.run = Some(Run { seg, prev_seg: Some(prev), ..run });
        Ok(())
    }

    fn server_connected(&mut self, db: &Db, r: ServerRef, at: i64) -> DbResult<bool> {
        self.conn = Some(r.clone());
        let Some(run) = self.run.as_mut() else { return Ok(false) };
        match &run.seg.server {
            None => {
                // Loading / main menu before joining counts as part of that server's session.
                db.session_set_server(run.seg.id, &r)?;
                run.seg.server = Some(r);
                Ok(true)
            }
            Some(cur) if same_server(cur, &r) => {
                // Reconnect to the same server: same session; learn the name if it was missing.
                if cur.name.is_none() && r.name.is_some() {
                    db.session_set_server(run.seg.id, &r)?;
                    run.seg.server = Some(r);
                }
                Ok(false)
            }
            Some(_) => {
                self.split(db, at, EndReason::ServerChange, Some(r))?;
                Ok(true)
            }
        }
    }

    fn server_disconnected(&mut self, db: &Db, at: i64) -> DbResult<bool> {
        // FiveM holds one connection at a time: any disconnect ends it.
        self.conn = None;
        match self.run.as_ref() {
            Some(run) if run.seg.server.is_some() => {
                self.split(db, at, EndReason::Disconnect, None)?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn perf_sample(&mut self, db: &Db, fps: f32, low1: f32, ping_ms: Option<u32>, at: i64) -> DbResult<()> {
        let Some(run) = self.run.as_mut() else { return Ok(()) };
        let seg = &mut run.seg;
        let n = seg.acc.perf_n;
        seg.acc.fps = running_avg(seg.acc.fps, n, fps);
        seg.acc.low1 = running_avg(seg.acc.low1, n, low1);
        seg.acc.perf_n = n + 1;
        // Ping has its own count: samples taken in the menu (no server) carry none.
        if let Some(p) = ping_ms.filter(|_| seg.server.is_some()) {
            seg.acc.ping = running_avg(seg.acc.ping, seg.acc.ping_n, p as f32);
            seg.acc.ping_n += 1;
        }
        seg.last_seen = seg.last_seen.max(at);
        seg.unflushed += 1;
        if seg.unflushed >= FLUSH_EVERY {
            Self::flush(db, seg)?;
        }
        Ok(())
    }

    /// Heartbeat (every 30 s from the service): remembers that the session is still going, so a
    /// launcher killed mid-session loses at most that much play time.
    pub fn tick(&mut self, db: &Db, now: i64) -> DbResult<()> {
        if let Some(run) = self.run.as_mut().filter(|r| !r.recovered) {
            run.seg.last_seen = run.seg.last_seen.max(now);
            Self::flush(db, &mut run.seg)?;
        }
        Ok(())
    }

    /// After a restart, once the game watcher has looked at the processes: resume the restored
    /// session if its game still runs, else close it where it was last seen.
    pub fn recover_check(&mut self, db: &Db, game_pid: Option<u32>) -> DbResult<bool> {
        let Some(run) = self.run.as_mut().filter(|r| r.recovered) else { return Ok(false) };
        if game_pid.is_some() && game_pid == run.pid {
            run.recovered = false;
            return Ok(false);
        }
        let end = run.seg.last_seen;
        self.close_run(db, end, EndReason::Lost)?;
        self.conn = None;
        Ok(true)
    }

    /// Stores one crash and marks the session it happened in. Returns `(added, linked, updated)`.
    fn record_crash(&mut self, db: &Db, c: &CrashImport, source: &str, now: i64) -> DbResult<(bool, bool, bool)> {
        let session = db.session_at(c.at, CRASH_GRACE_MS, now)?.map(|s| s.session);
        if let Some(s) = &session {
            db.session_mark_crashed(s.id)?;
            if let Some(run) = self.run.as_mut().filter(|r| r.seg.id == s.id) {
                run.seg.crashed = true;
            }
        }
        let rec = CrashRecord {
            crash_id: c.crash_id.clone(),
            at: c.at,
            session_id: session.as_ref().map(|s| s.id),
            server_key: c.server_key.clone().or_else(|| session.as_ref().and_then(|s| s.server_key.clone())),
            server_name: c.server_name.clone().or_else(|| session.as_ref().and_then(|s| s.server_name.clone())),
            profile_id: c.profile_id.clone().or_else(|| session.as_ref().and_then(|s| s.profile_id.clone())),
            build: c.build.or_else(|| session.as_ref().and_then(|s| s.build)),
            mods: if c.mods.is_empty() { session.as_ref().map(|s| s.mods.clone()).unwrap_or_default() } else { c.mods.clone() },
            signature: c.signature.clone(),
            source: source.into(),
        };
        let added = db.crash_insert(&rec)?;
        let updated = !added && db.crash_fill(&rec)?;
        Ok((added, session.is_some(), updated))
    }

    /// Crash history from the crash section (its public `list` command, passed by the UI).
    /// Idempotent: a crash already known (live or imported) only gets its empty fields filled.
    pub fn import_crashes(&mut self, db: &Db, items: &[CrashImport], now: i64) -> DbResult<ImportReport> {
        let mut rep = ImportReport { received: items.len() as u32, ..Default::default() };
        // History the user cleared stays cleared: the crash section still has it and would hand it back.
        let cleared_at = db.state_get::<i64>(CLEARED_AT).unwrap_or(i64::MIN);
        db.transaction(|| {
            for c in items.iter().filter(|c| c.at >= cleared_at) {
                let (added, linked, updated) = self.record_crash(db, c, "import", now)?;
                rep.added += added as u32;
                rep.linked += (added && linked) as u32;
                rep.updated += updated as u32;
            }
            Ok(())
        })?;
        Ok(rep)
    }

    /// Play history from the servers section's connection history (its public `connections`
    /// command, passed by the UI). One finished stay = one session. Idempotent: a stay that
    /// overlaps any recorded session (live, or backfilled before) is skipped, so running it again
    /// adds nothing. Crashes imported earlier that fall inside a new session are linked to it.
    pub fn import_connections(&mut self, db: &Db, items: &[ConnectionImport], _now: i64) -> DbResult<ConnectionImportReport> {
        let mut rep = ConnectionImportReport { received: items.len() as u32, ..Default::default() };
        let cleared_at = db.state_get::<i64>(CLEARED_AT).unwrap_or(i64::MIN);
        db.transaction(|| {
            for c in items {
                let Some(end) = c.disconnected_at.filter(|e| *e >= c.connected_at && c.connected_at >= cleared_at) else {
                    rep.skipped += 1;
                    continue;
                };
                if db.session_overlaps(c.connected_at, end)? {
                    rep.skipped += 1;
                    continue;
                }
                let server = c.endpoint.clone().map(|endpoint| ServerRef { endpoint, key: c.server_key.clone(), name: c.server_name.clone() });
                let reason = match c.reason.as_deref() {
                    Some("game_exited" | "log_end" | "new_session") => EndReason::Exit,
                    Some("lost") => EndReason::Lost,
                    Some("reconnect") => EndReason::ServerChange,
                    _ => EndReason::Disconnect,
                };
                let id = db.session_insert_closed(
                    &NewSession { game_id: None, started_at: c.connected_at, server: server.as_ref(), profile_id: None, build: c.build, pid: None, mods: &[] },
                    end,
                    reason,
                )?;
                rep.added += 1;
                rep.crashes_linked += db.crashes_link_orphans(id, c.connected_at, end, CRASH_GRACE_MS)?;
            }
            Ok(())
        })?;
        Ok(rep)
    }

    /// After "clear stats": a game that is still running starts a fresh session now.
    pub fn after_clear(&mut self, db: &Db, now: i64) -> DbResult<()> {
        db.state_set(CLEARED_AT, &now)?;
        let Some(run) = self.run.take() else { return Ok(()) };
        let server = run.seg.server.clone();
        let seg = self.open_seg(db, None, now, server, run.build, run.pid)?;
        self.run = Some(Run { game_id: seg.id, seg, prev_seg: None, ..run });
        Ok(())
    }
}
