//! Step 5: for each factor (mod, server, profile, build) compare crashes per session with the
//! factor against crashes per session without it. A "pattern" needs at least `MIN_CRASHES`
//! crashes with the factor, sessions without it to compare against, and a big difference.

use std::collections::{BTreeMap, BTreeSet};

use crate::model::{Pattern, PatternFactor};

pub const MIN_CRASHES: u32 = 3;
/// rate_with must be at least this many times rate_without…
pub const MIN_RATIO: f64 = 2.0;
/// …and at least this much higher in absolute terms (crashes per session).
pub const MIN_DIFF: f64 = 0.2;

#[derive(Debug, Clone, Default)]
pub struct CrashFactors {
    pub id: String,
    pub server_key: Option<String>,
    pub server_name: Option<String>,
    pub profile_id: Option<String>,
    pub build: Option<u32>,
    pub mods: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct SessionFactors {
    pub id: i64,
    pub server_key: Option<String>,
    pub profile_id: Option<String>,
    pub build: Option<u32>,
    pub mods: Vec<String>,
}

type Key = (PatternFactor, String);

fn crash_keys(c: &CrashFactors) -> BTreeSet<Key> {
    let mut k = BTreeSet::new();
    if let Some(s) = &c.server_key {
        k.insert((PatternFactor::Server, s.clone()));
    }
    if let Some(p) = &c.profile_id {
        k.insert((PatternFactor::Profile, p.clone()));
    }
    if let Some(b) = c.build {
        k.insert((PatternFactor::Build, b.to_string()));
    }
    for m in &c.mods {
        k.insert((PatternFactor::Mod, m.clone()));
    }
    k
}

fn session_keys(s: &SessionFactors) -> BTreeSet<Key> {
    crash_keys(&CrashFactors {
        id: String::new(),
        server_key: s.server_key.clone(),
        server_name: None,
        profile_id: s.profile_id.clone(),
        build: s.build,
        mods: s.mods.clone(),
    })
}

/// Every pattern found, strongest (largest rate difference) first.
pub fn detect(crashes: &[CrashFactors], sessions: &[SessionFactors]) -> Vec<Pattern> {
    let total_crashes = crashes.len() as u32;
    let total_sessions = sessions.len() as u32;
    let mut crash_count: BTreeMap<Key, u32> = BTreeMap::new();
    let mut labels: BTreeMap<Key, String> = BTreeMap::new();
    for c in crashes {
        for k in crash_keys(c) {
            if k.0 == PatternFactor::Server {
                if let Some(n) = &c.server_name {
                    labels.insert(k.clone(), n.clone());
                }
            }
            *crash_count.entry(k).or_default() += 1;
        }
    }
    let mut session_count: BTreeMap<Key, u32> = BTreeMap::new();
    for s in sessions {
        for k in session_keys(s) {
            *session_count.entry(k).or_default() += 1;
        }
    }
    let mut out = Vec::new();
    for (key, cw) in crash_count {
        if cw < MIN_CRASHES {
            continue;
        }
        // A crash is always inside a session, even one the app did not see (history scan).
        let sw = session_count.get(&key).copied().unwrap_or(0).max(cw);
        let total_s = total_sessions.max(total_crashes);
        let cwo = total_crashes - cw;
        let swo = total_s.saturating_sub(sw).max(cwo);
        if swo == 0 {
            continue; // every session had it: nothing to compare with
        }
        let rate_with = f64::from(cw) / f64::from(sw);
        let rate_without = f64::from(cwo) / f64::from(swo);
        if rate_with - rate_without >= MIN_DIFF && (rate_without == 0.0 || rate_with / rate_without >= MIN_RATIO) {
            out.push(Pattern {
                factor: key.0,
                label: labels.get(&key).cloned(),
                value: key.1,
                crashes_with: cw,
                sessions_with: sw,
                crashes_without: cwo,
                sessions_without: swo,
                rate_with,
                rate_without,
            });
        }
    }
    out.sort_by(|a, b| (b.rate_with - b.rate_without).total_cmp(&(a.rate_with - a.rate_without)));
    out
}

/// Patterns that apply to one crash.
pub fn for_crash(all: &[Pattern], c: &CrashFactors) -> Vec<Pattern> {
    let keys = crash_keys(c);
    all.iter().filter(|p| keys.contains(&(p.factor, p.value.clone()))).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crash(id: &str, server: &str, mods: &[&str]) -> CrashFactors {
        CrashFactors {
            id: id.into(),
            server_key: Some(server.into()),
            server_name: Some(format!("Server {server}")),
            profile_id: Some("balanced".into()),
            build: Some(3258),
            mods: mods.iter().map(|m| m.to_string()).collect(),
        }
    }

    fn session(id: i64, server: &str, mods: &[&str]) -> SessionFactors {
        SessionFactors {
            id,
            server_key: Some(server.into()),
            profile_id: Some("balanced".into()),
            build: Some(3258),
            mods: mods.iter().map(|m| m.to_string()).collect(),
        }
    }

    #[test]
    fn finds_a_crashy_server_and_mod() {
        // Server A: 4 crashes in 5 sessions. Server B: 1 crash in 10 sessions.
        // Mod "car-pack" was active in every crash on A.
        let mut sessions = Vec::new();
        for i in 0..5 {
            sessions.push(session(i, "A", &["car-pack"]));
        }
        for i in 5..15 {
            sessions.push(session(i, "B", &[]));
        }
        let crashes = vec![
            crash("1", "A", &["car-pack"]),
            crash("2", "A", &["car-pack"]),
            crash("3", "A", &["car-pack"]),
            crash("4", "A", &["car-pack"]),
            crash("5", "B", &[]),
        ];
        let p = detect(&crashes, &sessions);
        let server = p.iter().find(|p| p.factor == PatternFactor::Server).expect("server pattern");
        assert_eq!(server.value, "A");
        assert_eq!(server.label.as_deref(), Some("Server A"));
        assert_eq!((server.crashes_with, server.sessions_with, server.crashes_without, server.sessions_without), (4, 5, 1, 10));
        assert!(p.iter().any(|p| p.factor == PatternFactor::Mod && p.value == "car-pack"));
        // profile and build are in every session: no comparison, no pattern
        assert!(!p.iter().any(|p| matches!(p.factor, PatternFactor::Profile | PatternFactor::Build)));
        assert_eq!(for_crash(&p, &crashes[0]).len(), 2);
        assert!(for_crash(&p, &crashes[4]).is_empty());
    }

    #[test]
    fn needs_three_crashes() {
        let sessions: Vec<_> = (0..10).map(|i| session(i, if i < 2 { "A" } else { "B" }, &[])).collect();
        let crashes = vec![crash("1", "A", &[]), crash("2", "A", &[])];
        assert!(detect(&crashes, &sessions).is_empty());
    }

    #[test]
    fn no_pattern_when_rates_are_similar() {
        // A: 3 crashes / 10 sessions, B: 3 crashes / 10 sessions.
        let sessions: Vec<_> = (0..20).map(|i| session(i, if i < 10 { "A" } else { "B" }, &[])).collect();
        let crashes: Vec<_> = (0..6).map(|i| crash(&i.to_string(), if i < 3 { "A" } else { "B" }, &[])).collect();
        assert!(detect(&crashes, &sessions).is_empty());
    }

    #[test]
    fn history_without_sessions_is_handled() {
        // Initial scan: crashes but no recorded sessions; nothing to compare -> no pattern, no panic.
        let crashes: Vec<_> = (0..5).map(|i| crash(&i.to_string(), "A", &[])).collect();
        assert!(detect(&crashes, &[]).is_empty());
    }
}
