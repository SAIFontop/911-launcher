//! Aggregates over recorded sessions and crashes (SYSTEM.md 2.7 "الرسوم").
//!
//! Pure functions over rows loaded from `stats.db`, so they are tested without a database.
//! Rules:
//! - play time is the part of each session inside the window (a session across the window's
//!   start, or across midnight for per-day buckets, is split);
//! - a session counts in a window when it overlaps it; in a day/week bucket when it *started* in it;
//! - performance averages are weighted by play time, over sessions that have samples.

use std::collections::{BTreeMap, HashMap};

use chrono::{Local, TimeZone};

use crate::model::{
    Bucket, BuildAgg, CrashRecord, CrashesBreakdown, Factor, FactorRow, PerfPoint, Period, PeriodAgg, ServerAgg, Session, StatsRange, Streak, Summary, Window,
    DAY_MS,
};

/// Offset of local time from UTC at `at`, in ms (DST aware).
pub fn local_offset_ms(at: i64) -> i64 {
    Local.timestamp_millis_opt(at).single().map(|d| d.offset().local_minus_utc() as i64 * 1000).unwrap_or(0)
}

/// Last sessions shown in the streak strip.
pub const STREAK_RECENT: usize = 24;

fn clip_ms(s: &Session, w: &Window, now: i64) -> i64 {
    w.overlap_ms(s.started_at, s.end_or(now))
}

/// Duration-weighted mean of `(value, weight)` pairs with a value.
#[derive(Default, Clone, Copy)]
struct WMean {
    sum: f64,
    w: f64,
}

impl WMean {
    fn add(&mut self, v: Option<f32>, weight_ms: i64) {
        if let Some(v) = v.filter(|v| v.is_finite()) {
            // A session shorter than a second still counts a little.
            let w = weight_ms.max(1) as f64;
            self.sum += v as f64 * w;
            self.w += w;
        }
    }
    fn get(&self) -> Option<f32> {
        (self.w > 0.0).then(|| (self.sum / self.w) as f32)
    }
}

pub struct Totals {
    pub play_s: i64,
    pub sessions: u32,
    pub fps: Option<f32>,
}

fn totals(sessions: &[Session], w: &Window, now: i64) -> Totals {
    let mut play = 0;
    let mut n = 0;
    let mut fps = WMean::default();
    for s in sessions {
        let c = clip_ms(s, w, now);
        if c > 0 || (w.contains(s.started_at) && s.end_or(now) == s.started_at) {
            n += 1;
        }
        play += c;
        fps.add(s.avg_fps, c);
    }
    Totals { play_s: play / 1000, sessions: n, fps: fps.get() }
}

/// Sessions since the last crash, the best such run, and the last sessions' crash flags.
/// `sessions` and `crashes` cover all time, oldest first.
pub fn streak(sessions: &[Session], crashes: &[CrashRecord], now: i64) -> Streak {
    let last_crash_at = crashes
        .iter()
        .map(|c| c.at)
        .chain(sessions.iter().filter(|s| s.crashed).map(|s| s.started_at))
        .max();
    let after: Vec<&Session> = sessions.iter().filter(|s| !s.crashed && last_crash_at.is_none_or(|t| s.started_at > t)).collect();

    // Timeline of sessions and crashes outside any session: both end a run.
    enum Ev {
        Session(bool),
        LooseCrash,
    }
    let mut tl: Vec<(i64, Ev)> = sessions.iter().map(|s| (s.started_at, Ev::Session(s.crashed))).collect();
    tl.extend(crashes.iter().filter(|c| c.session_id.is_none()).map(|c| (c.at, Ev::LooseCrash)));
    tl.sort_by_key(|(t, _)| *t);
    let (mut best, mut cur) = (0u32, 0u32);
    for (_, e) in &tl {
        match e {
            Ev::Session(false) => cur += 1,
            Ev::Session(true) | Ev::LooseCrash => {
                best = best.max(cur);
                cur = 0;
            }
        }
    }
    best = best.max(cur);

    let start = sessions.len().saturating_sub(STREAK_RECENT);
    Streak {
        sessions: after.len() as u32,
        play_s: after.iter().map(|s| (s.end_or(now) - s.started_at) / 1000).sum(),
        last_crash_at,
        best,
        recent: sessions[start..].iter().map(|s| s.crashed).collect(),
    }
}

pub struct SummaryInput<'a> {
    pub range: StatsRange,
    pub now: i64,
    /// Sessions overlapping the window.
    pub sessions: &'a [Session],
    /// Sessions overlapping the previous window (empty for `All`).
    pub prev_sessions: &'a [Session],
    /// Crashes in the window.
    pub crashes: &'a [CrashRecord],
    /// All sessions and crashes (streak).
    pub all_sessions: &'a [Session],
    pub all_crashes: &'a [CrashRecord],
    pub live: Option<Session>,
}

pub fn summary(i: SummaryInput<'_>) -> Summary {
    let w = i.range.window(i.now);
    let t = totals(i.sessions, &w, i.now);
    let prev = i.range.previous(i.now).map(|pw| totals(i.prev_sessions, &pw, i.now));
    let mut low1 = WMean::default();
    let mut ping = WMean::default();
    let mut runs: Vec<i64> = Vec::new();
    let mut servers: Vec<&str> = Vec::new();
    for s in i.sessions {
        let c = clip_ms(s, &w, i.now);
        low1.add(s.low1, c);
        ping.add(s.avg_ping, c);
        runs.push(s.game_id);
        if let Some(k) = s.server_key.as_deref() {
            servers.push(k);
        }
    }
    runs.sort_unstable();
    runs.dedup();
    servers.sort_unstable();
    servers.dedup();
    let top_server = by_server(i.sessions, i.crashes, &w, i.now).into_iter().find(|a| a.server_key.is_some());
    Summary {
        range: i.range,
        since: w.since,
        until: w.until,
        play_s: t.play_s,
        prev_play_s: prev.as_ref().map(|p| p.play_s),
        sessions: t.sessions,
        prev_sessions: prev.as_ref().map(|p| p.sessions),
        game_runs: runs.len() as u32,
        servers: servers.len() as u32,
        crashes: i.crashes.len() as u32,
        longest_s: i.sessions.iter().map(|s| (s.end_or(i.now) - s.started_at) / 1000).max().unwrap_or(0),
        avg_session_s: if t.sessions > 0 { t.play_s / t.sessions as i64 } else { 0 },
        avg_fps: t.fps,
        low1: low1.get(),
        avg_ping: ping.get(),
        prev_avg_fps: prev.and_then(|p| p.fps),
        streak: streak(i.all_sessions, i.all_crashes, i.now),
        first_at: i.sessions.iter().map(|s| s.started_at).min(),
        last_at: i.sessions.iter().map(|s| s.end_or(i.now)).max(),
        top_server,
        live: i.live,
    }
}

#[derive(Default)]
struct Group {
    play: i64,
    sessions: u32,
    crashes: u32,
    fps: WMean,
    ping: WMean,
    last: i64,
    name: Option<(i64, String)>,
    endpoint: Option<(i64, String)>,
}

/// Play time per server, most played first. Sessions without server are one group (`None`).
pub fn by_server(sessions: &[Session], crashes: &[CrashRecord], w: &Window, now: i64) -> Vec<ServerAgg> {
    let mut groups: HashMap<Option<String>, Group> = HashMap::new();
    for s in sessions {
        let c = clip_ms(s, w, now);
        let g = groups.entry(s.server_key.clone()).or_default();
        g.play += c;
        g.sessions += 1;
        g.fps.add(s.avg_fps, c);
        g.ping.add(s.avg_ping, c);
        g.last = g.last.max(s.end_or(now));
        if let Some(n) = &s.server_name {
            if g.name.as_ref().is_none_or(|(t, _)| s.started_at >= *t) {
                g.name = Some((s.started_at, n.clone()));
            }
        }
        if let Some(e) = &s.endpoint {
            if g.endpoint.as_ref().is_none_or(|(t, _)| s.started_at >= *t) {
                g.endpoint = Some((s.started_at, e.clone()));
            }
        }
    }
    for c in crashes {
        if let Some(g) = groups.get_mut(&c.server_key) {
            g.crashes += 1;
        }
    }
    let total: i64 = groups.values().map(|g| g.play).sum();
    let mut out: Vec<ServerAgg> = groups
        .into_iter()
        .map(|(key, g)| ServerAgg {
            server_key: key,
            server_name: g.name.map(|(_, n)| n),
            endpoint: g.endpoint.map(|(_, e)| e),
            play_s: g.play / 1000,
            sessions: g.sessions,
            crashes: g.crashes,
            avg_fps: g.fps.get(),
            avg_ping: g.ping.get(),
            last_played: g.last,
            share: if total > 0 { (g.play as f64 / total as f64) as f32 } else { 0.0 },
        })
        .collect();
    out.sort_by(|a, b| b.play_s.cmp(&a.play_s).then(b.last_played.cmp(&a.last_played)));
    out
}

/// Play time per game build, most played first.
pub fn by_build(sessions: &[Session], crashes: &[CrashRecord], w: &Window, now: i64) -> Vec<BuildAgg> {
    let mut groups: BTreeMap<Option<u32>, Group> = BTreeMap::new();
    for s in sessions {
        let c = clip_ms(s, w, now);
        let g = groups.entry(s.build).or_default();
        g.play += c;
        g.sessions += 1;
        g.fps.add(s.avg_fps, c);
    }
    for c in crashes {
        groups.entry(c.build).or_default().crashes += 1;
    }
    let mut out: Vec<BuildAgg> = groups
        .into_iter()
        .map(|(build, g)| BuildAgg { build, play_s: g.play / 1000, sessions: g.sessions, crashes: g.crashes, avg_fps: g.fps.get() })
        .collect();
    out.sort_by(|a, b| b.play_s.cmp(&a.play_s).then(b.crashes.cmp(&a.crashes)));
    out
}

/// Start (local midnight, Unix ms) of the bucket that contains `t`.
pub fn bucket_start(t: i64, bucket: Bucket, tz: &dyn Fn(i64) -> i64) -> i64 {
    let off = tz(t);
    let day = (t + off).div_euclid(DAY_MS);
    let day = match bucket {
        Bucket::Day => day,
        // 1970-01-01 was a Thursday; Monday = 0.
        Bucket::Week => day - (day + 3).rem_euclid(7),
    };
    let local_midnight = day * DAY_MS;
    // Offset at the midnight itself (DST changes during the day).
    local_midnight - tz(local_midnight - off)
}

fn next_bucket(start: i64, bucket: Bucket, tz: &dyn Fn(i64) -> i64) -> i64 {
    let span = match bucket {
        Bucket::Day => DAY_MS,
        Bucket::Week => 7 * DAY_MS,
    };
    // +3 h absorbs a DST shift of the bucket length.
    bucket_start(start + span + 3 * 3_600_000, bucket, tz)
}

/// Play time per local day or week. Every bucket of the window is present, empty ones too.
pub fn by_period(sessions: &[Session], crashes: &[CrashRecord], w: &Window, now: i64, bucket: Bucket, tz: &dyn Fn(i64) -> i64) -> Period {
    let first = w.since.or_else(|| sessions.iter().map(|s| s.started_at).chain(crashes.iter().map(|c| c.at)).min());
    let Some(first) = first else { return Period { bucket, points: Vec::new() } };
    let mut points: Vec<PeriodAgg> = Vec::new();
    let mut fps: Vec<WMean> = Vec::new();
    let mut b = bucket_start(first, bucket, tz);
    while b <= w.until {
        points.push(PeriodAgg { start: b, play_s: 0, sessions: 0, crashes: 0, avg_fps: None });
        fps.push(WMean::default());
        b = next_bucket(b, bucket, tz);
    }
    let index = |t: i64, points: &[PeriodAgg]| -> Option<usize> {
        let i = points.partition_point(|p| p.start <= t);
        (i > 0).then(|| i - 1)
    };
    let mut play_ms = vec![0i64; points.len()];
    for s in sessions {
        let (a, e) = (w.since.map_or(s.started_at, |x| s.started_at.max(x)), s.end_or(now).min(w.until));
        let mut t = a;
        while t < e {
            let Some(i) = index(t, &points) else { break };
            let end = points.get(i + 1).map_or(e, |p| p.start.min(e));
            if end <= t {
                break;
            }
            play_ms[i] += end - t;
            fps[i].add(s.avg_fps, end - t);
            t = end;
        }
        if w.contains(s.started_at) {
            if let Some(i) = index(s.started_at, &points) {
                points[i].sessions += 1;
            }
        }
    }
    for c in crashes.iter().filter(|c| w.contains(c.at)) {
        if let Some(i) = index(c.at, &points) {
            points[i].crashes += 1;
        }
    }
    for (i, p) in points.iter_mut().enumerate() {
        p.play_s = play_ms[i] / 1000;
        p.avg_fps = fps[i].get();
    }
    Period { bucket, points }
}

fn rows(factor: Factor, crashes: BTreeMap<String, u32>, sessions: &HashMap<String, u32>, labels: &HashMap<String, String>) -> Vec<FactorRow> {
    let mut out: Vec<FactorRow> = crashes
        .into_iter()
        .map(|(value, n)| {
            let s = sessions.get(&value).copied().unwrap_or(0);
            FactorRow {
                factor,
                label: labels.get(&value).cloned(),
                crashes: n,
                sessions: s,
                rate: if s > 0 { n as f32 / s as f32 } else { n as f32 },
                value,
            }
        })
        .collect();
    out.sort_by(|a, b| b.crashes.cmp(&a.crashes).then(b.rate.total_cmp(&a.rate)).then(a.value.cmp(&b.value)));
    out
}

/// Crashes per server, profile, mod and build, each with the number of sessions that had it.
pub fn crashes_breakdown(sessions: &[Session], crashes: &[CrashRecord]) -> CrashesBreakdown {
    let mut s_server: HashMap<String, u32> = HashMap::new();
    let mut s_profile: HashMap<String, u32> = HashMap::new();
    let mut s_mod: HashMap<String, u32> = HashMap::new();
    let mut s_build: HashMap<String, u32> = HashMap::new();
    let mut labels: HashMap<String, String> = HashMap::new();
    for s in sessions {
        if let Some(k) = &s.server_key {
            *s_server.entry(k.clone()).or_default() += 1;
            if let Some(n) = &s.server_name {
                labels.insert(k.clone(), n.clone());
            }
        }
        if let Some(p) = &s.profile_id {
            *s_profile.entry(p.clone()).or_default() += 1;
        }
        for m in &s.mods {
            *s_mod.entry(m.clone()).or_default() += 1;
        }
        if let Some(b) = s.build {
            *s_build.entry(b.to_string()).or_default() += 1;
        }
    }
    let (mut c_server, mut c_profile, mut c_mod, mut c_build) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
    for c in crashes {
        if let Some(k) = &c.server_key {
            *c_server.entry(k.clone()).or_insert(0u32) += 1;
            if let Some(n) = &c.server_name {
                labels.entry(k.clone()).or_insert_with(|| n.clone());
            }
        }
        if let Some(p) = &c.profile_id {
            *c_profile.entry(p.clone()).or_insert(0u32) += 1;
        }
        for m in &c.mods {
            *c_mod.entry(m.clone()).or_insert(0u32) += 1;
        }
        if let Some(b) = c.build {
            *c_build.entry(b.to_string()).or_insert(0u32) += 1;
        }
    }
    let none = HashMap::new();
    CrashesBreakdown {
        total: crashes.len() as u32,
        in_sessions: crashes.iter().filter(|c| c.session_id.is_some()).count() as u32,
        by_server: rows(Factor::Server, c_server, &s_server, &labels),
        by_profile: rows(Factor::Profile, c_profile, &s_profile, &none),
        by_mod: rows(Factor::Mod, c_mod, &s_mod, &none),
        by_build: rows(Factor::Build, c_build, &s_build, &none),
    }
}

/// One point per session with performance data, oldest first.
pub fn perf_trend(sessions: &[Session]) -> Vec<PerfPoint> {
    sessions
        .iter()
        .filter(|s| s.avg_fps.is_some() || s.avg_ping.is_some())
        .map(|s| PerfPoint { session_id: s.id, at: s.started_at, server_key: s.server_key.clone(), avg_fps: s.avg_fps, low1: s.low1, avg_ping: s.avg_ping })
        .collect()
}
