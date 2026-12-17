//! Steps 2, 3 and 6: stable signature, knowledge-base matching (`rules/crash_kb.json`) and confidence.
//!
//! A rule lists independent kinds of evidence (`match`). Each kind that is present counts once.
//! Confidence = `confirmed` with two or more kinds, `likely` with one, capped by the rule's own
//! `confidence` (its ceiling: a rule whose evidence is never conclusive says `likely`).

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::model::{Confidence, Evidence, KbMatch, KbText, LoadedModule, MemoryState, ModuleCategory, WinEvent};
use crate::modules::{glob, ModuleClasses};

/// `exception_code | module | offset (rounded down to 0x10) | build`.
pub fn signature(code: u32, module: Option<&str>, offset: Option<u64>, build: Option<u32>) -> String {
    format!(
        "{:#010x}|{}|{}|{}",
        code,
        module.map(str::to_lowercase).unwrap_or_else(|| "?".into()),
        offset.map(|o| format!("{:#x}", o & !0xF)).unwrap_or_else(|| "?".into()),
        build.map(|b| b.to_string()).unwrap_or_else(|| "?".into()),
    )
}

/// Short, stable fingerprint of a signature (first 8 hex chars of BLAKE3).
pub fn short_signature(sig: &str) -> String {
    blake3::hash(sig.as_bytes()).to_hex()[..8].to_string()
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct MemoryCond {
    pub load_pct_min: Option<u32>,
    pub commit_pct_min: Option<u32>,
    pub pagefile_free_mb_max: Option<u32>,
    pub streaming_oom: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct MatchSpec {
    pub module: Vec<String>,
    pub module_category: Vec<ModuleCategory>,
    pub exception_code: Vec<String>,
    /// Access-violation target addresses (hex), e.g. `0xdeed`.
    pub access_address: Vec<String>,
    /// Access violation on an address below 64 KiB (null pointer + small offset)…
    pub null_pointer: Option<bool>,
    /// …except these deliberate addresses (e.g. FiveM's `0xdeed` error stop).
    pub null_pointer_ignore: Vec<String>,
    pub log_contains: Vec<String>,
    pub fivem_name: Vec<String>,
    /// FiveM's own `crash-data.json` has an explanation for this crash.
    pub fivem_known: Option<bool>,
    pub loaded_module: Vec<String>,
    pub loaded_category: Vec<ModuleCategory>,
    /// `tdr` (System 4101) or `app_error` (Application 1000/1001 for the game).
    pub event: Vec<String>,
    pub memory: Option<MemoryCond>,
    pub packs_pct_min: Option<u32>,
    pub mod_change_within_min: Option<u32>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct KbEntry {
    pub id: String,
    pub cause_key: String,
    #[serde(rename = "match")]
    pub matcher: MatchSpec,
    /// Kinds that must all be present (e.g. `["module"]`).
    pub require: Vec<String>,
    pub fix_ids: Vec<String>,
    /// Ceiling for this rule.
    pub confidence: Option<String>,
    pub text: BTreeMap<String, KbTextIn>,
    /// What the rule matches and why (documentation, not shown as fact).
    pub evidence: String,
    pub sources: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct KbTextIn {
    pub title: String,
    pub cause: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct KnowledgeBase {
    pub version: u32,
    pub module_classes: ModuleClasses,
    pub entries: Vec<KbEntry>,
}

impl KnowledgeBase {
    pub fn parse(json: &str) -> Result<Self, String> {
        let kb: KnowledgeBase = serde_json::from_str(json).map_err(|e| format!("crash_kb.json: {e}"))?;
        let mut seen = std::collections::HashSet::new();
        for e in &kb.entries {
            if e.id.is_empty() || !seen.insert(e.id.clone()) {
                return Err(format!("crash_kb.json: empty or duplicate id `{}`", e.id));
            }
            if !e.text.contains_key("en") || !e.text.contains_key("ar") {
                return Err(format!("crash_kb.json: `{}` needs en and ar text", e.id));
            }
        }
        Ok(kb)
    }
}

/// Everything known about one crash, as input to matching.
#[derive(Debug, Clone)]
pub struct Facts<'a> {
    pub code: Option<u32>,
    pub module: Option<&'a str>,
    pub module_category: Option<ModuleCategory>,
    pub access_address: Option<u64>,
    pub modules: &'a [LoadedModule],
    pub log: &'a [String],
    pub error_message: Option<&'a str>,
    pub fivem_name: Option<&'a str>,
    pub fivem_known: Option<&'a str>,
    pub events: &'a [WinEvent],
    pub memory: &'a MemoryState,
    pub packs: Option<(u32, u32)>,
    pub minutes_since_mod_change: Option<u32>,
}

static NO_MEMORY: MemoryState = MemoryState {
    ram_total_mb: None,
    ram_available_mb: None,
    memory_load_pct: None,
    commit_used_mb: None,
    commit_limit_mb: None,
    pagefile_total_mb: None,
    pagefile_free_mb: None,
    process_private_mb: None,
    process_working_set_mb: None,
    process_virtual_mb: None,
    streaming_oom: None,
    vram_mb: None,
};

impl Default for Facts<'_> {
    fn default() -> Self {
        Facts {
            code: None,
            module: None,
            module_category: None,
            access_address: None,
            modules: &[],
            log: &[],
            error_message: None,
            fivem_name: None,
            fivem_known: None,
            events: &[],
            memory: &NO_MEMORY,
            packs: None,
            minutes_since_mod_change: None,
        }
    }
}

fn parse_hex(s: &str) -> Option<u64> {
    let s = s.trim();
    let s = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")).unwrap_or(s);
    u64::from_str_radix(s, 16).ok()
}

fn ev(kind: &str, detail: impl Into<String>) -> Evidence {
    Evidence { kind: kind.into(), detail: detail.into() }
}

fn check(m: &MatchSpec, f: &Facts) -> Vec<Evidence> {
    let mut out = Vec::new();
    if let Some(module) = f.module {
        if m.module.iter().any(|g| glob(g, module)) {
            out.push(ev("module", module));
        }
    }
    if let Some(cat) = f.module_category {
        if m.module_category.contains(&cat) {
            out.push(ev("module_category", format!("{} ({cat:?})", f.module.unwrap_or("?"))));
        }
    }
    if let Some(code) = f.code {
        if m.exception_code.iter().filter_map(|c| parse_hex(c)).any(|c| c == u64::from(code)) {
            out.push(ev("exception_code", format!("{code:#010x}")));
        }
    }
    if let Some(addr) = f.access_address {
        if m.access_address.iter().filter_map(|a| parse_hex(a)).any(|a| a == addr) {
            out.push(ev("access_address", format!("{addr:#x}")));
        } else if m.null_pointer == Some(true) && addr < 0x10000 && !m.null_pointer_ignore.iter().filter_map(|a| parse_hex(a)).any(|a| a == addr) {
            out.push(ev("null_pointer", format!("{addr:#x}")));
        }
    }
    if !m.log_contains.is_empty() {
        let hit = f
            .log
            .iter()
            .map(String::as_str)
            .chain(f.error_message)
            .find(|line| {
                let l = line.to_lowercase();
                m.log_contains.iter().any(|n| l.contains(&n.to_lowercase()))
            });
        if let Some(line) = hit {
            out.push(ev("log", line.trim().chars().take(300).collect::<String>()));
        }
    }
    if let Some(name) = f.fivem_name {
        if m.fivem_name.iter().any(|n| n == name) {
            out.push(ev("fivem_name", name));
        }
    }
    if m.fivem_known == Some(true) {
        if let Some(text) = f.fivem_known {
            out.push(ev("fivem_known", text.chars().take(300).collect::<String>()));
        }
    }
    let loaded: Vec<&str> = f
        .modules
        .iter()
        .filter(|lm| m.loaded_module.iter().any(|g| glob(g, &lm.name)) || m.loaded_category.contains(&lm.category))
        .map(|lm| lm.name.as_str())
        .collect();
    if !loaded.is_empty() {
        out.push(ev("loaded_module", loaded.join(", ")));
    }
    for kind in &m.event {
        let hit = f.events.iter().find(|e| match kind.as_str() {
            "tdr" => e.id == 4101,
            "app_error" => e.id == 1000 || e.id == 1001,
            _ => false,
        });
        if let Some(e) = hit {
            out.push(ev("event", format!("{} {}: {}", e.log, e.id, e.summary)));
            break;
        }
    }
    if let Some(c) = &m.memory {
        let mem = f.memory;
        let mut why = Vec::new();
        if let (Some(min), Some(v)) = (c.load_pct_min, mem.memory_load_pct) {
            if v >= min {
                why.push(format!("RAM {v}% used"));
            }
        }
        if let (Some(min), Some(u), Some(l)) = (c.commit_pct_min, mem.commit_used_mb, mem.commit_limit_mb) {
            if l > 0 && u * 100 / l >= min {
                why.push(format!("commit {u} / {l} MB"));
            }
        }
        if let (Some(max), Some(v)) = (c.pagefile_free_mb_max, mem.pagefile_free_mb) {
            if v <= max {
                why.push(format!("page file free {v} MB"));
            }
        }
        if c.streaming_oom == Some(true) && mem.streaming_oom == Some(true) {
            why.push("GTA streaming out of memory".into());
        }
        if !why.is_empty() {
            out.push(ev("memory", why.join(", ")));
        }
    }
    if let (Some(min), Some((used, max))) = (m.packs_pct_min, f.packs) {
        if max > 0 && used * 100 / max >= min {
            out.push(ev("gamelog", format!("{used} / {max} pack files mounted")));
        }
    }
    if let (Some(within), Some(mins)) = (m.mod_change_within_min, f.minutes_since_mod_change) {
        if mins <= within {
            out.push(ev("mod_change", format!("mods changed {mins} min before the crash")));
        }
    }
    out
}

fn text(e: &KbEntry, lang: &str) -> KbText {
    e.text.get(lang).map(|t| KbText { title: t.title.clone(), cause: t.cause.clone() }).unwrap_or_default()
}

/// All matching rules, best first.
pub fn match_all(kb: &KnowledgeBase, f: &Facts) -> Vec<KbMatch> {
    let mut out: Vec<(usize, KbMatch)> = Vec::new();
    for (i, e) in kb.entries.iter().enumerate() {
        let evidence = check(&e.matcher, f);
        if evidence.is_empty() || !e.require.iter().all(|r| evidence.iter().any(|x| &x.kind == r)) {
            continue;
        }
        let by_evidence = if evidence.len() >= 2 { Confidence::Confirmed } else { Confidence::Likely };
        let cap = e.confidence.as_deref().map(Confidence::parse).unwrap_or(Confidence::Confirmed);
        let confidence = by_evidence.min(cap).max(Confidence::Likely);
        out.push((
            i,
            KbMatch {
                kb_id: e.id.clone(),
                cause_key: e.cause_key.clone(),
                en: text(e, "en"),
                ar: text(e, "ar"),
                fix_ids: e.fix_ids.clone(),
                confidence,
                evidence,
            },
        ));
    }
    out.sort_by(|(ia, a), (ib, b)| b.confidence.cmp(&a.confidence).then(b.evidence.len().cmp(&a.evidence.len())).then(ia.cmp(ib)));
    out.into_iter().map(|(_, m)| m).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::PathKind;

    fn kb() -> KnowledgeBase {
        KnowledgeBase::parse(
            r#"{ "version": 1, "entries": [
            { "id": "gpu", "cause_key": "c.gpu", "match": { "module": ["nvwgf2um*.dll"], "event": ["tdr"], "log_contains": ["ERR_GFX_D3D"] },
              "require": ["module"], "fix_ids": ["sys.gpu_driver"], "confidence": "confirmed",
              "text": { "en": { "title": "GPU", "cause": "c" }, "ar": { "title": "GPU", "cause": "c" } } },
            { "id": "mem", "cause_key": "c.mem", "match": { "memory": { "commit_pct_min": 90 }, "null_pointer": true },
              "confidence": "likely", "text": { "en": { "title": "M", "cause": "m" }, "ar": { "title": "M", "cause": "m" } } },
            { "id": "overlay", "cause_key": "c.o", "match": { "module_category": ["overlay"] }, "require": ["module_category"],
              "text": { "en": { "title": "O", "cause": "o" }, "ar": { "title": "O", "cause": "o" } } }
            ] }"#,
        )
        .unwrap()
    }

    fn tdr() -> WinEvent {
        WinEvent { log: "System".into(), id: 4101, provider: "Display".into(), at: 0.0, summary: "nvlddmkm".into() }
    }

    #[test]
    fn signature_is_stable_and_rounded() {
        let a = signature(0xC0000005, Some("GTA5.exe"), Some(0x93afd7), Some(3258));
        assert_eq!(a, "0xc0000005|gta5.exe|0x93afd0|3258");
        assert_eq!(a, signature(0xC0000005, Some("gta5.EXE"), Some(0x93afd1), Some(3258)));
        assert_ne!(a, signature(0xC0000005, Some("GTA5.exe"), Some(0x93afe0), Some(3258)));
        assert_eq!(short_signature(&a), short_signature(&a.clone()));
        assert_eq!(short_signature(&a).len(), 8);
        assert_eq!(signature(0xC0000409, None, None, None), "0xc0000409|?|?|?");
    }

    #[test]
    fn confidence_from_evidence_count() {
        let kb = kb();
        let mem = MemoryState::default();
        let events = [tdr()];
        // module + TDR -> confirmed
        let f = Facts { module: Some("nvwgf2umx.dll"), events: &events, memory: &mem, ..Default::default() };
        let m = match_all(&kb, &f);
        assert_eq!(m[0].kb_id, "gpu");
        assert_eq!(m[0].confidence, Confidence::Confirmed);
        assert_eq!(m[0].evidence.len(), 2);
        // module alone -> likely
        let f = Facts { module: Some("nvwgf2umx.dll"), memory: &mem, ..Default::default() };
        assert_eq!(match_all(&kb, &f)[0].confidence, Confidence::Likely);
        // TDR without the required module -> no match
        let f = Facts { module: Some("GTA5.exe"), events: &events, memory: &mem, ..Default::default() };
        assert!(match_all(&kb, &f).is_empty());
    }

    #[test]
    fn ceiling_caps_confidence() {
        let kb = kb();
        let mem = MemoryState { commit_used_mb: Some(95), commit_limit_mb: Some(100), ..Default::default() };
        let f = Facts { access_address: Some(0x48), memory: &mem, ..Default::default() };
        let m = match_all(&kb, &f);
        assert_eq!(m[0].kb_id, "mem");
        assert_eq!(m[0].evidence.len(), 2);
        assert_eq!(m[0].confidence, Confidence::Likely, "rule ceiling is likely");
    }

    #[test]
    fn category_rule_and_ranking() {
        let kb = kb();
        let mem = MemoryState::default();
        let mods = [LoadedModule {
            name: "DiscordHook64.dll".into(),
            path_kind: PathKind::UserProfile,
            category: ModuleCategory::Overlay,
            version: None,
            base: "0x0".into(),
            size: 0,
            flag: Some("overlay".into()),
        }];
        let f = Facts { module: Some("DiscordHook64.dll"), module_category: Some(ModuleCategory::Overlay), modules: &mods, memory: &mem, ..Default::default() };
        let m = match_all(&kb, &f);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].kb_id, "overlay");
        assert!(m.iter().all(|x| x.confidence >= Confidence::Likely));
    }

    #[test]
    fn rejects_bad_kb() {
        assert!(KnowledgeBase::parse(r#"{"entries":[{"id":"a","text":{"en":{}}}]}"#).is_err());
        assert!(KnowledgeBase::parse(r#"{"entries":[{"id":"a","text":{"en":{},"ar":{}}},{"id":"a","text":{"en":{},"ar":{}}}]}"#).is_err());
        assert!(KnowledgeBase::parse("not json").is_err());
    }
}
