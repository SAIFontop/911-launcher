//! `resources(key)` grouping and `compare(a, b)`.

use crate::model::{CompareRow, CompareView, Framework, ResourceGroup, ResourceGroupKind, ResourcesView, Server, ServerView};
use crate::rules::FrameworkRules;

const VOICE: &[&str] = &["pma-voice", "mumble-voip", "saltychat", "tokovoip_script", "tokovoip", "yaca-voice", "yaca"];
const DATABASE: &[&str] = &["oxmysql", "mysql-async", "ghmattimysql", "ghmattimysql-master", "fivem-mysql", "couchdb", "mongodb", "redis"];
const ADMIN: &[&str] = &["monitor", "easyadmin", "vmenu", "txadmin", "rconlog"];

fn framework_prefixes(fw: Framework) -> &'static [&'static str] {
    match fw {
        Framework::QbCore => &["qb-"],
        Framework::Qbox => &["qbx_", "qbx-", "qb-"],
        Framework::Esx => &["esx_", "esx-", "es_"],
        Framework::Vrp => &["vrp"],
        Framework::Nd => &["nd_", "nd-"],
        _ => &[],
    }
}

pub fn group(rules: &FrameworkRules, s: &Server) -> ResourcesView {
    let mut groups: Vec<ResourceGroup> = [
        ResourceGroupKind::Framework,
        ResourceGroupKind::Anticheat,
        ResourceGroupKind::Voice,
        ResourceGroupKind::Database,
        ResourceGroupKind::Admin,
        ResourceGroupKind::Other,
    ]
    .into_iter()
    .map(|kind| ResourceGroup { kind, names: Vec::new() })
    .collect();
    let prefixes = framework_prefixes(s.framework);
    for r in &s.resources {
        let lc = r.to_ascii_lowercase();
        let kind = if rules.is_framework_resource(s.framework, r) || prefixes.iter().any(|p| lc.starts_with(p)) {
            ResourceGroupKind::Framework
        } else if rules.is_anticheat_resource(r) {
            ResourceGroupKind::Anticheat
        } else if VOICE.contains(&lc.as_str()) {
            ResourceGroupKind::Voice
        } else if DATABASE.contains(&lc.as_str()) {
            ResourceGroupKind::Database
        } else if ADMIN.contains(&lc.as_str()) {
            ResourceGroupKind::Admin
        } else {
            ResourceGroupKind::Other
        };
        groups.iter_mut().find(|g| g.kind == kind).unwrap().names.push(r.clone());
    }
    for g in groups.iter_mut() {
        g.names.sort_by_key(|n| n.to_ascii_lowercase());
    }
    groups.retain(|g| !g.names.is_empty());
    ResourcesView { total: s.resources.len() as u32, framework: s.framework, anticheat: s.anticheat.clone(), groups }
}

pub fn compare(a: ServerView, b: ServerView) -> CompareView {
    fn row(field: &str, a: Option<String>, b: Option<String>) -> CompareRow {
        CompareRow { field: field.into(), same: a == b, a, b }
    }
    let (x, y) = (&a.server, &b.server);
    let s = |v: &Option<String>| v.clone();
    let n = |v: Option<u32>| v.map(|n| n.to_string());
    let rows = vec![
        row("players", Some(format!("{}/{}", x.clients, x.max_clients)), Some(format!("{}/{}", y.clients, y.max_clients))),
        row("ping_ms", n(a.ping_ms), n(b.ping_ms)),
        row("framework", Some(x.framework.as_str().into()), Some(y.framework.as_str().into())),
        row("enforce_build", n(x.enforce_build), n(y.enforce_build)),
        row("pure_level", x.pure_level.map(|p| p.to_string()), y.pure_level.map(|p| p.to_string())),
        row("onesync", x.onesync.map(|o| o.to_string()), y.onesync.map(|o| o.to_string())),
        row("country", s(&x.country), s(&y.country)),
        row("locale", s(&x.locale), s(&y.locale)),
        row("endpoint_kind", x.endpoint.as_ref().map(|e| format!("{:?}", e.kind).to_lowercase()), y.endpoint.as_ref().map(|e| format!("{:?}", e.kind).to_lowercase())),
        row("anticheat", Some(x.anticheat.join(", ")), Some(y.anticheat.join(", "))),
        row("resources", Some(x.resources.len().to_string()), Some(y.resources.len().to_string())),
        row("server_version", s(&x.server_version), s(&y.server_version)),
        row("upvote_power", Some(x.upvote_power.to_string()), Some(y.upvote_power.to_string())),
    ];
    CompareView { a, b, rows }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::Rules;
    use crate::stream::Enricher;

    #[test]
    fn groups_resources() {
        let json: serde_json::Value = serde_json::from_str(include_str!("../tests/fixtures/single_sample.json")).unwrap();
        let rules = Rules::builtin();
        let mut s = Enricher { rules: &rules, geo: None }.from_single(&json, 1).unwrap();
        s.resources.extend(["qb-core", "qb-phone", "FiveGuard"].map(String::from));
        Enricher { rules: &rules, geo: None }.derive(&mut s);
        let v = group(&rules.frameworks, &s);
        let names = |k: ResourceGroupKind| v.groups.iter().find(|g| g.kind == k).map(|g| g.names.clone()).unwrap_or_default();
        assert_eq!(v.framework, Framework::QbCore);
        assert_eq!(names(ResourceGroupKind::Framework), ["qb-core", "qb-phone"]);
        assert_eq!(names(ResourceGroupKind::Anticheat), ["FiveGuard"]);
        assert_eq!(names(ResourceGroupKind::Voice), ["pma-voice"]);
        assert_eq!(names(ResourceGroupKind::Database), ["oxmysql", "redis"]);
        assert_eq!(names(ResourceGroupKind::Admin), ["monitor"]);
        assert_eq!(v.total, 12);
        assert_eq!(v.groups.iter().map(|g| g.names.len() as u32).sum::<u32>(), 12);
    }
}
