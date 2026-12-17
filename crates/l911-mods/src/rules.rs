//! `rules/pure_level.json` (SYSTEM.md 2.3.5) and `rules/mods_graphics_presets.json`.
//! Compiled in; a newer valid copy in `<app data>\rules\` wins (rules update without an app update).

use crate::model::{Category, PureCompat};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

pub const PURE_LEVEL_JSON: &str = include_str!("../../../rules/pure_level.json");
pub const PRESETS_JSON: &str = include_str!("../../../rules/mods_graphics_presets.json");
pub const TIMECYCLE_SCHEMA: &str = include_str!("../../../schemas/timecycle.json");
pub const WEATHER_SCHEMA: &str = include_str!("../../../schemas/weather.json");
pub const WEAPONS_SCHEMA: &str = include_str!("../../../schemas/weapons.json");

#[derive(Debug, Clone, Deserialize)]
pub struct Level {
    pub allowed: Vec<Category>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ClassRule {
    #[serde(default)]
    pub ext: Vec<String>,
    #[serde(default)]
    pub contains: Vec<String>,
    #[serde(default)]
    pub name: Vec<String>,
    pub category: Category,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PureRules {
    pub version: u32,
    pub levels: BTreeMap<String, Level>,
    pub confidence: BTreeMap<String, String>,
    pub classify: Vec<ClassRule>,
    pub default: Category,
}

impl PureRules {
    pub fn embedded() -> PureRules {
        serde_json::from_str(PURE_LEVEL_JSON).expect("embedded rules/pure_level.json is valid (tested)")
    }

    /// Embedded, or `<dir>/pure_level.json` when it parses and is not older.
    pub fn load(override_dir: Option<&Path>) -> PureRules {
        let base = Self::embedded();
        let Some(dir) = override_dir else { return base };
        match std::fs::read(dir.join("pure_level.json")).ok().map(|b| serde_json::from_slice::<PureRules>(&b)) {
            Some(Ok(r)) if r.version >= base.version => r,
            Some(Err(e)) => {
                tracing::warn!(%e, "ignoring rules/pure_level.json override");
                base
            }
            _ => base,
        }
    }

    /// Category of one file (a target path, entry or package file name).
    pub fn classify(&self, path: &str) -> Category {
        let p = path.replace('\\', "/").to_ascii_lowercase();
        let name = p.rsplit('/').next().unwrap_or(&p).to_string();
        let ext = name.rsplit_once('.').map(|(_, e)| e.to_string()).unwrap_or_default();
        for r in &self.classify {
            let hit = r.ext.iter().any(|e| name.ends_with(&format!(".{e}")) || ext == *e)
                || r.contains.iter().any(|c| p.contains(c.as_str()))
                || r.name.iter().any(|g| glob(g, &name));
            if hit {
                return r.category;
            }
        }
        self.default
    }

    pub fn allowed(&self, level: u8, cat: Category) -> bool {
        match self.levels.get(&level.min(2).to_string()) {
            Some(l) => l.allowed.contains(&cat),
            None => level == 0,
        }
    }

    pub fn compat(&self, cat: Category) -> PureCompat {
        PureCompat { level0: self.allowed(0, cat), level1: self.allowed(1, cat), level2: self.allowed(2, cat) }
    }

    pub fn confidence(&self, cat: Category) -> String {
        self.confidence.get(cat.as_str()).cloned().unwrap_or_else(|| "likely".into())
    }
}

/// `*` wildcard match (whole string, case already folded).
pub fn glob(pattern: &str, s: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == s;
    }
    let mut rest = s;
    for (i, part) in parts.iter().enumerate() {
        if i == 0 {
            if !rest.starts_with(part) {
                return false;
            }
            rest = &rest[part.len()..];
        } else if i == parts.len() - 1 {
            return rest.ends_with(part);
        } else if let Some(pos) = rest.find(part) {
            rest = &rest[pos + part.len()..];
        } else {
            return false;
        }
    }
    true
}

#[derive(Debug, Clone, Deserialize)]
pub struct PresetFile {
    pub presets: Vec<crate::model::Preset>,
}

#[derive(Debug, Clone, Deserialize)]
struct RawPreset {
    id: String,
    name: crate::model::Text,
    description: crate::model::Text,
    changes: Vec<crate::model::PresetChange>,
}

#[derive(Debug, Clone, Deserialize)]
struct RawPresetFile {
    presets: Vec<RawPreset>,
}

pub fn presets() -> Vec<crate::model::Preset> {
    let f: RawPresetFile = serde_json::from_str(PRESETS_JSON).expect("embedded presets are valid (tested)");
    f.presets
        .into_iter()
        .map(|p| crate::model::Preset { id: p.id, name: p.name, description: p.description, changes: p.changes, applied: false })
        .collect()
}

#[derive(Debug, Clone, Deserialize)]
pub struct WeaponStatDef {
    pub key: String,
    pub min: f64,
    pub max: f64,
}

#[derive(Debug, Clone, Deserialize)]
struct WeaponsSchema {
    stats: Vec<WeaponStatDef>,
}

pub fn weapon_stats() -> Vec<WeaponStatDef> {
    serde_json::from_str::<WeaponsSchema>(WEAPONS_SCHEMA).expect("embedded weapons schema is valid (tested)").stats
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_rules_parse_and_classify() {
        let r = PureRules::embedded();
        assert_eq!(r.classify("plugins/OpenCamera.asi"), Category::Plugin);
        assert_eq!(r.classify("x64/audio/sfx/RESIDENT.rpf/x.awc"), Category::Audio);
        assert_eq!(r.classify("common/data/visualsettings.dat"), Category::Graphics);
        assert_eq!(r.classify("common/data/timecycle/w_clear.xml"), Category::Graphics);
        assert_eq!(r.classify("x64/models/cdimages/weapons.rpf/w_pi_pistol.ydr"), Category::Models);
        assert_eq!(r.classify("common/data/ai/weapons.meta"), Category::GameplayData);
        assert_eq!(r.classify("client/main.lua"), Category::Scripts);
        assert!(r.allowed(0, Category::Plugin));
        assert!(r.allowed(1, Category::Audio) && r.allowed(1, Category::Graphics) && !r.allowed(1, Category::Models));
        assert!(!r.allowed(2, Category::Audio) && !r.allowed(2, Category::Graphics));
        assert_eq!(r.confidence(Category::Graphics), "likely");
    }

    #[test]
    fn presets_and_schemas_parse() {
        assert!(presets().len() >= 5);
        assert!(weapon_stats().iter().any(|s| s.key == "Damage"));
        for s in [TIMECYCLE_SCHEMA, WEATHER_SCHEMA] {
            serde_json::from_str::<serde_json::Value>(s).unwrap();
        }
        assert!(glob("w_*.xml", "w_clear.xml") && !glob("w_*.xml", "x_clear.xml") && glob("*.fxc", "a.fxc"));
    }
}
