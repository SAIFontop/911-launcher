//! Change detection (SYSTEM.md 2.1 "كشف التغييرات"): `enforce_build`, `pure_level`,
//! `server_version`, `resources` (added / removed), `endpoint`.

use crate::model::{EndpointSource, Server, ServerChange};

fn opt<T: ToString>(v: &Option<T>) -> Option<String> {
    v.as_ref().map(|x| x.to_string())
}

/// Differences between two snapshots of the same server. A field is compared only when both
/// snapshots actually know it (list data has no resources / pure level, so a list refresh
/// after a details fetch is not a "change").
pub fn detect(old: &Server, new: &Server, at: i64) -> Vec<ServerChange> {
    let mut out = Vec::new();
    let mut push = |field: &str, o: Option<String>, n: Option<String>| {
        out.push(ServerChange { key: new.key.clone(), at, field: field.to_string(), old: o, new: n });
    };
    if old.enforce_build.is_some() && new.enforce_build.is_some() && old.enforce_build != new.enforce_build {
        push("enforce_build", opt(&old.enforce_build), opt(&new.enforce_build));
    }
    let both_detailed = old.details_at.is_some() && new.details_at.is_some();
    if both_detailed {
        if old.pure_level != new.pure_level {
            push("pure_level", opt(&old.pure_level), opt(&new.pure_level));
        }
        if old.server_version.is_some() && new.server_version.is_some() && old.server_version != new.server_version {
            push("server_version", old.server_version.clone(), new.server_version.clone());
        }
        if !old.resources.is_empty() && !new.resources.is_empty() {
            let removed: Vec<&str> = old.resources.iter().filter(|r| !new.resources.contains(r)).map(String::as_str).collect();
            let added: Vec<&str> = new.resources.iter().filter(|r| !old.resources.contains(r)).map(String::as_str).collect();
            if !removed.is_empty() || !added.is_empty() {
                let join = |v: Vec<&str>| (!v.is_empty()).then(|| v.join(", "));
                push("resources", join(removed), join(added));
            }
        }
    }
    let api_addr = |s: &Server| s.endpoint.as_ref().filter(|e| e.source == EndpointSource::Api).map(|e| e.address.clone());
    if let (Some(a), Some(b)) = (api_addr(old), api_addr(new)) {
        if a != b {
            push("endpoint", Some(a), Some(b));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::Rules;
    use crate::stream::Enricher;

    fn detailed() -> Server {
        let json: serde_json::Value = serde_json::from_str(include_str!("../tests/fixtures/single_sample.json")).unwrap();
        let rules = Rules::builtin();
        Enricher { rules: &rules, geo: None }.from_single(&json, 1).unwrap()
    }

    #[test]
    fn detects_changes_between_two_versions() {
        let old = detailed();
        let mut new = old.clone();
        assert!(detect(&old, &new, 2).is_empty(), "identical snapshots");
        new.enforce_build = Some(3258);
        new.pure_level = Some(1);
        new.server_version = Some("FXServer-master SERVER v1.0.0.40000 win32".into());
        new.resources.retain(|r| r != "redis");
        new.resources.push("qb-core".into());
        new.resources.push("ox_lib".into());
        let rules = Rules::builtin();
        new.connect_endpoints = vec!["198.51.100.99:30120".into()];
        new.endpoint = None;
        Enricher { rules: &rules, geo: None }.derive(&mut new);
        let ch = detect(&old, &new, 7);
        let by = |f: &str| ch.iter().find(|c| c.field == f).unwrap_or_else(|| panic!("no {f} change"));
        assert_eq!(ch.len(), 5);
        assert_eq!((by("enforce_build").old.as_deref(), by("enforce_build").new.as_deref()), (Some("2944"), Some("3258")));
        assert_eq!((by("pure_level").old.as_deref(), by("pure_level").new.as_deref()), (Some("0"), Some("1")));
        assert_eq!(by("resources").old.as_deref(), Some("redis"));
        assert_eq!(by("resources").new.as_deref(), Some("qb-core, ox_lib"));
        assert_eq!(by("endpoint").new.as_deref(), Some("198.51.100.99:30120"));
        assert!(by("server_version").new.as_deref().unwrap().contains("40000"));
        assert!(ch.iter().all(|c| c.at == 7 && c.key == "abc123x"));
    }

    #[test]
    fn list_data_is_not_a_change() {
        let old = detailed();
        let mut list_only = old.clone();
        list_only.details_at = None;
        list_only.resources.clear();
        list_only.pure_level = None;
        assert!(detect(&old, &list_only, 2).is_empty());
        assert!(detect(&list_only, &old, 2).is_empty());
    }
}
