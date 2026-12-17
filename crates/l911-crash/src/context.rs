//! Step 4: what was active when the game crashed, built from core events.
//!
//! - server: last `ServerConnected` (kept until `ServerDisconnected` or a new connection);
//! - profile: last `ProfileActivated`;
//! - mods: the set maintained from `ModChanged` (the mods section arrives in wave 3; until then
//!   the set is empty and stays correct as soon as its events start flowing);
//! - VRAM: last `PerfSample` (only trusted if younger than 30 s at crash time);
//! - game sessions (`GameStarted` → `GameExited`) are stored for the pattern denominators.

use std::collections::BTreeSet;

use l911_core::events::{CoreEvent, ModChangeKind};
use serde::{Deserialize, Serialize};

use crate::db::Db;
use crate::model::CrashContext;

const PERF_MAX_AGE_MS: i64 = 30_000;
/// A crash dump may be finished a little after the game process is gone.
const SESSION_GRACE_MS: i64 = 5 * 60_000;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ServerInfo {
    pub key: Option<String>,
    pub name: Option<String>,
    pub endpoint: String,
    pub at: i64,
}

#[derive(Debug, Clone, Default)]
pub struct Session {
    pub db_id: Option<i64>,
    pub started_at: i64,
    pub ended_at: Option<i64>,
    pub build: Option<u32>,
    pub crashed: bool,
}

#[derive(Debug, Default)]
pub struct Tracker {
    pub server: Option<ServerInfo>,
    pub profile_id: Option<String>,
    pub mods: BTreeSet<String>,
    pub last_mod_change: Option<i64>,
    pub vram: Option<(u32, i64)>,
    pub session: Option<Session>,
}

impl Tracker {
    /// Restore what survives restarts (active mods, profile).
    pub fn load(db: &Db) -> Self {
        Tracker {
            mods: db.state_get::<BTreeSet<String>>("active_mods").unwrap_or_default(),
            profile_id: db.state_get::<String>("profile_id"),
            last_mod_change: db.state_get::<i64>("last_mod_change"),
            ..Default::default()
        }
    }

    /// Apply one core event. `now` is used for events that carry no timestamp.
    pub fn apply(&mut self, ev: &CoreEvent, now: i64, db: Option<&Db>) {
        match ev {
            CoreEvent::GameStarted { build, at, .. } => {
                let mods: Vec<String> = self.mods.iter().cloned().collect();
                let db_id = db.and_then(|db| {
                    db.session_start(*at, self.server.as_ref().and_then(|s| s.key.as_deref()), self.profile_id.as_deref(), *build, &mods)
                        .ok()
                });
                self.session = Some(Session { db_id, started_at: *at, ended_at: None, build: *build, crashed: false });
            }
            CoreEvent::GameExited { at, .. } => {
                if let Some(s) = self.session.as_mut() {
                    s.ended_at = Some(*at);
                    if let (Some(db), Some(id)) = (db, s.db_id) {
                        let _ = db.session_end(id, *at, s.crashed);
                    }
                }
            }
            CoreEvent::ServerConnected { endpoint, server_key, server_name, at, .. } => {
                self.server = Some(ServerInfo { key: server_key.clone(), name: server_name.clone(), endpoint: endpoint.clone(), at: *at });
                if let (Some(db), Some(s)) = (db, self.session.as_ref()) {
                    if let (Some(id), None) = (s.db_id, s.ended_at) {
                        let _ = db.session_set_server(id, server_key.as_deref());
                    }
                }
            }
            CoreEvent::ServerDisconnected { endpoint, .. } => {
                if self.server.as_ref().is_some_and(|s| &s.endpoint == endpoint) {
                    self.server = None;
                }
            }
            CoreEvent::ProfileActivated { profile_id } => {
                self.profile_id = Some(profile_id.clone());
                if let Some(db) = db {
                    let _ = db.state_set("profile_id", profile_id);
                }
            }
            CoreEvent::ModChanged { mod_id, kind, .. } => {
                let active = match kind {
                    ModChangeKind::Installed | ModChangeKind::Enabled | ModChangeKind::Updated | ModChangeKind::Restored => Some(true),
                    ModChangeKind::Uninstalled | ModChangeKind::Disabled => Some(false),
                    // Disabled only for one session by preflight; restored afterwards.
                    ModChangeKind::TemporarilyDisabled => Some(false),
                };
                match active {
                    Some(true) => {
                        self.mods.insert(mod_id.clone());
                    }
                    Some(false) => {
                        self.mods.remove(mod_id);
                    }
                    None => {}
                }
                // Temporary disable/restore by preflight is not a user change.
                if !matches!(kind, ModChangeKind::TemporarilyDisabled | ModChangeKind::Restored) {
                    self.last_mod_change = Some(now);
                }
                if let Some(db) = db {
                    let _ = db.state_set("active_mods", &self.mods);
                    if let Some(t) = self.last_mod_change {
                        let _ = db.state_set("last_mod_change", &t);
                    }
                }
            }
            CoreEvent::PerfSample { vram_mb: Some(v), at, .. } => self.vram = Some((*v, *at)),
            _ => {}
        }
    }

    /// Is a crash at `at` part of the current (or just-ended) game session?
    pub fn in_session(&self, at: i64) -> bool {
        self.session.as_ref().is_some_and(|s| at + SESSION_GRACE_MS >= s.started_at && s.ended_at.is_none_or(|e| at <= e + SESSION_GRACE_MS))
    }

    /// Context for a crash at `at`; `live` = seen while the app was running.
    pub fn context_for(&self, at: i64, live: bool) -> CrashContext {
        if !live || !self.in_session(at) {
            return CrashContext { source: "history".into(), ..Default::default() };
        }
        CrashContext {
            server_key: self.server.as_ref().and_then(|s| s.key.clone()),
            server_name: self.server.as_ref().and_then(|s| s.name.clone()),
            endpoint: self.server.as_ref().map(|s| s.endpoint.clone()),
            profile_id: self.profile_id.clone(),
            mods: self.mods.iter().cloned().collect(),
            vram_mb: self.vram.filter(|(_, t)| (at - t).abs() <= PERF_MAX_AGE_MS).map(|(v, _)| v),
            minutes_since_mod_change: self.last_mod_change.filter(|t| *t <= at).map(|t| ((at - t) / 60_000) as u32),
            source: "live".into(),
        }
    }

    /// Record that the current session crashed (pattern numerator for sessions).
    pub fn mark_crashed(&mut self, at: i64, db: Option<&Db>) {
        if !self.in_session(at) {
            return;
        }
        if let Some(s) = self.session.as_mut() {
            s.crashed = true;
            if let (Some(db), Some(id)) = (db, s.db_id) {
                let _ = db.session_mark_crashed(id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use l911_core::events::EndpointKind;

    #[test]
    fn builds_context_from_events() {
        let db = Db::memory().unwrap();
        let mut t = Tracker::load(&db);
        t.apply(&CoreEvent::ProfileActivated { profile_id: "cinematic".into() }, 0, Some(&db));
        t.apply(&CoreEvent::ModChanged { mod_id: "cars".into(), kind: ModChangeKind::Installed, backup_id: None }, 1_000, Some(&db));
        t.apply(&CoreEvent::ModChanged { mod_id: "old".into(), kind: ModChangeKind::Installed, backup_id: None }, 1_000, Some(&db));
        t.apply(&CoreEvent::ModChanged { mod_id: "old".into(), kind: ModChangeKind::Uninstalled, backup_id: None }, 2_000, Some(&db));
        t.apply(&CoreEvent::GameStarted { pid: 1, build: Some(3258), at: 10_000 }, 10_000, Some(&db));
        t.apply(
            &CoreEvent::ServerConnected {
                endpoint: "1.2.3.4:30120".into(),
                endpoint_kind: EndpointKind::Direct,
                server_key: Some("abc".into()),
                server_name: Some("Test RP".into()),
                build: Some(3258),
                pure_level: Some(1),
                at: 20_000,
            },
            20_000,
            Some(&db),
        );
        t.apply(
            &CoreEvent::PerfSample { fps: 60.0, low1: 40.0, frametime_ms: 16.0, gpu_temp: None, cpu_temp: None, vram_mb: Some(7600), vram_total_mb: Some(8188), ram_mb: None, ping_ms: None, at: 200_000 },
            200_000,
            Some(&db),
        );
        let c = t.context_for(210_000, true);
        assert_eq!(c.source, "live");
        assert_eq!(c.server_key.as_deref(), Some("abc"));
        assert_eq!(c.server_name.as_deref(), Some("Test RP"));
        assert_eq!(c.profile_id.as_deref(), Some("cinematic"));
        assert_eq!(c.mods, vec!["cars".to_string()]);
        assert_eq!(c.vram_mb, Some(7600));
        assert_eq!(c.minutes_since_mod_change, Some(3));
        // stale perf sample is not used
        assert_eq!(t.context_for(300_000, true).vram_mb, None);
        // history crashes get no live context
        assert_eq!(t.context_for(210_000, false).source, "history");

        t.mark_crashed(210_000, Some(&db));
        t.apply(&CoreEvent::GameExited { pid: 1, exit_code: None, duration_s: 200, at: 211_000 }, 211_000, Some(&db));
        let s = db.sessions().unwrap();
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].server_key.as_deref(), Some("abc"));
        assert_eq!(s[0].mods, vec!["cars".to_string()]);

        // persisted state survives a restart
        let t2 = Tracker::load(&db);
        assert_eq!(t2.profile_id.as_deref(), Some("cinematic"));
        assert!(t2.mods.contains("cars"));
        // long after the session: not "in session"
        assert_eq!(t.context_for(211_000 + 10 * 60_000, true).source, "history");
    }
}
