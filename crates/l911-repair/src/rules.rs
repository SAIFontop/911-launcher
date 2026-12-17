//! `rules/conflicting_software.json`: compiled in, overridable by `<app data>\rules\` when the
//! override is valid and not older (same scheme as the crash KB).

use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::BTreeMap;

pub const BUNDLED: &str = include_str!("../../../rules/conflicting_software.json");

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ConflictText {
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ConflictEntry {
    pub id: String,
    pub processes: Vec<String>,
    pub name: String,
    pub kind: String,
    pub severity: String,
    pub fix_id: String,
    pub confidence: String,
    pub text: BTreeMap<String, ConflictText>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ConflictRules {
    pub version: u32,
    pub entries: Vec<ConflictEntry>,
}

impl ConflictRules {
    pub fn parse(text: &str) -> Result<Self, String> {
        let r: ConflictRules = serde_json::from_str(text).map_err(|e| e.to_string())?;
        for e in &r.entries {
            if e.processes.is_empty() || !["warning", "info"].contains(&e.severity.as_str()) {
                return Err(format!("{}: needs processes and severity warning|info", e.id));
            }
            for l in ["en", "ar"] {
                if e.text.get(l).is_none_or(|t| t.reason.trim().is_empty()) {
                    return Err(format!("{}: missing {l} text", e.id));
                }
            }
        }
        Ok(r)
    }

    pub fn bundled() -> Self {
        Self::parse(BUNDLED).expect("bundled conflicting_software.json is valid (tested)")
    }

    pub fn load(override_path: &std::path::Path) -> Self {
        let bundled = Self::bundled();
        match std::fs::read_to_string(override_path).ok().map(|t| Self::parse(&t)) {
            Some(Ok(r)) if r.version >= bundled.version => r,
            Some(Err(e)) => {
                tracing::warn!(error = %e, "repair: invalid conflicting_software override, using bundled");
                bundled
            }
            _ => bundled,
        }
    }

    /// Entries whose process is running.
    pub fn matches(&self, running: &[String]) -> Vec<&ConflictEntry> {
        self.entries
            .iter()
            .filter(|e| e.processes.iter().any(|p| running.iter().any(|r| r.eq_ignore_ascii_case(p))))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_rules_are_valid_and_match_case_insensitively() {
        let r = ConflictRules::bundled();
        assert!(r.entries.len() >= 5);
        let m = r.matches(&["rtss.EXE".into(), "explorer.exe".into()]);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].id, "rtss");
        for e in &r.entries {
            assert!(crate::fixes::catalogue(&e.fix_id).is_some(), "{}: unknown fix {}", e.id, e.fix_id);
        }
    }

    #[test]
    fn override_needs_valid_and_newer() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("c.json");
        std::fs::write(&p, "{ not json").unwrap();
        assert_eq!(ConflictRules::load(&p), ConflictRules::bundled());
        std::fs::write(&p, r#"{"version": 0, "entries": []}"#).unwrap();
        assert_eq!(ConflictRules::load(&p), ConflictRules::bundled());
    }
}
