//! `schemas/gta5_settings.json` and `schemas/visualsettings.json` (SYSTEM.md part 3).
//!
//! Shipped inside the binary (`include_str!`) and overridable at runtime by a newer copy in
//! `<app data>\schemas\` (rules update without an app update). Every entry says how sure we are
//! (`confidence`): `observed` = seen on the user's machine, `documented` = known from public
//! documentation / the game's own defaults, `guess` = our best estimate, shown as such in the UI.

use crate::error::{FilesError, Result};
use crate::validate::{Issue, Severity};
use crate::visual::{parse_vs, parse_xml_settings};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::Path;

pub const GTA5_SETTINGS_JSON: &str = include_str!("../../../schemas/gta5_settings.json");
pub const VISUALSETTINGS_JSON: &str = include_str!("../../../schemas/visualsettings.json");

/// Bilingual text. `ar` may be missing (UI falls back to `en`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Text {
    pub en: String,
    #[serde(default)]
    pub ar: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    Observed,
    Documented,
    Guess,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Impact {
    None,
    Low,
    Medium,
    High,
    VeryHigh,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ValueType {
    Int,
    Float,
    Bool,
    Enum,
    String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct EnumOption {
    pub value: String,
    pub label: Text,
}

/// Estimated VRAM for some values (MB at 1080p), e.g. TextureQuality 0/1/2.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct VramPoint {
    pub value: String,
    pub mb: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Vram {
    pub points: Vec<VramPoint>,
    pub confidence: Confidence,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Group {
    pub id: String,
    pub label: Text,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct SettingDef {
    /// Element path under the root, `/` separated: `graphics/LodScale`.
    pub path: String,
    pub group: String,
    pub label: Text,
    pub description: Text,
    #[serde(rename = "type")]
    pub value_type: ValueType,
    #[serde(default)]
    pub min: Option<f64>,
    #[serde(default)]
    pub max: Option<f64>,
    #[serde(default)]
    pub step: Option<f64>,
    #[serde(default)]
    pub default: Option<String>,
    #[serde(default)]
    pub options: Vec<EnumOption>,
    pub impact: Impact,
    #[serde(default)]
    pub vram: Option<Vram>,
    pub confidence: Confidence,
    /// Not shown as a control (hardware/system values the game writes itself).
    #[serde(default)]
    pub readonly: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Gta5Schema {
    pub version: u32,
    pub file: String,
    pub sources: Vec<String>,
    pub groups: Vec<Group>,
    pub keys: Vec<SettingDef>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct VsCategory {
    pub id: String,
    pub label: Text,
    /// Key prefixes (lowercase) that belong here; the longest match wins.
    pub prefixes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct VsKeyDef {
    pub key: String,
    #[serde(default)]
    pub category: Option<String>,
    pub description: Text,
    /// Value the game ships (from update.rpf on the user's machine when observed).
    #[serde(default)]
    pub default: Option<f64>,
    /// Safe range: values outside get a warning, not a refusal.
    #[serde(default)]
    pub safe_min: Option<f64>,
    #[serde(default)]
    pub safe_max: Option<f64>,
    #[serde(default)]
    pub impact: Option<Impact>,
    pub confidence: Confidence,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct VsSchema {
    pub version: u32,
    pub file: String,
    pub sources: Vec<String>,
    pub categories: Vec<VsCategory>,
    /// Rule for keys without an explicit safe range: `[0, default × factor]` when default ≥ 0.
    pub default_safe_factor: f64,
    pub keys: Vec<VsKeyDef>,
}

impl VsSchema {
    pub fn key(&self, key: &str) -> Option<&VsKeyDef> {
        self.keys.iter().find(|k| k.key.eq_ignore_ascii_case(key))
    }

    pub fn category_of(&self, key: &str) -> String {
        if let Some(c) = self.key(key).and_then(|k| k.category.clone()) {
            return c;
        }
        let lower = key.to_lowercase();
        self.categories
            .iter()
            .flat_map(|c| c.prefixes.iter().map(move |p| (c, p)))
            .filter(|(_, p)| lower.starts_with(p.as_str()))
            .max_by_key(|(_, p)| p.len())
            .map(|(c, _)| c.id.clone())
            .unwrap_or_else(|| "other".into())
    }

    /// (min, max) safe range for a key, explicit or derived from its default.
    pub fn safe_range(&self, key: &str) -> Option<(f64, f64)> {
        let k = self.key(key)?;
        match (k.safe_min, k.safe_max) {
            (Some(a), Some(b)) => Some((a, b)),
            _ => {
                let d = k.default?;
                if d > 0.0 {
                    Some((0.0, d * self.default_safe_factor))
                } else {
                    None
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct Schemas {
    pub gta5: Gta5Schema,
    pub vs: VsSchema,
}

impl Schemas {
    /// Embedded copies.
    pub fn embedded() -> Self {
        Schemas {
            gta5: serde_json::from_str(GTA5_SETTINGS_JSON).expect("embedded gta5_settings.json is valid (tested)"),
            vs: serde_json::from_str(VISUALSETTINGS_JSON).expect("embedded visualsettings.json is valid (tested)"),
        }
    }

    /// Embedded copies, each replaced by `<dir>/<name>.json` when that file exists, parses and is not older.
    pub fn load(override_dir: Option<&Path>) -> Self {
        let mut s = Self::embedded();
        if let Some(dir) = override_dir {
            match read_override::<Gta5Schema>(&dir.join("gta5_settings.json")) {
                Ok(Some(g)) if g.version >= s.gta5.version => s.gta5 = g,
                Ok(_) => {}
                Err(e) => tracing::warn!(%e, "ignoring gta5_settings.json override"),
            }
            match read_override::<VsSchema>(&dir.join("visualsettings.json")) {
                Ok(Some(v)) if v.version >= s.vs.version => s.vs = v,
                Ok(_) => {}
                Err(e) => tracing::warn!(%e, "ignoring visualsettings.json override"),
            }
        }
        s
    }

    pub fn setting(&self, path: &str) -> Option<&SettingDef> {
        self.gta5.keys.iter().find(|k| k.path.eq_ignore_ascii_case(path))
    }

    /// Schema warnings for gta5_settings.xml (type, range, unknown key).
    pub fn check_gta5_settings(&self, text: &str) -> Vec<Issue> {
        let Ok(entries) = parse_xml_settings(text) else { return Vec::new() };
        let mut out = Vec::new();
        for e in entries {
            let Some(def) = self.setting(&e.key) else {
                out.push(issue(e.line, e.column, Severity::Info, "schema.unknown_key", format!("{} is not in the schema", e.key)));
                continue;
            };
            if let Err((code, msg)) = check_value(def, &e.value) {
                out.push(issue(e.line, e.column, Severity::Warning, code, msg));
            }
        }
        out
    }

    /// Schema warnings for visualsettings.dat (unknown key, outside safe range).
    pub fn check_visualsettings(&self, text: &str) -> Vec<Issue> {
        let mut out = Vec::new();
        for e in parse_vs(text) {
            if self.vs.key(&e.key).is_none() {
                out.push(issue(e.line, 1, Severity::Info, "schema.unknown_key", format!("{} is not in the schema", e.key)));
                continue;
            }
            if let (Some((lo, hi)), Some(v)) = (self.vs.safe_range(&e.key), crate::validate::parse_number(&e.value)) {
                if v < lo || v > hi {
                    out.push(issue(e.line, 1, Severity::Warning, "schema.outside_safe", format!("{} = {v} is outside the safe range {lo} – {hi}", e.key)));
                }
            }
        }
        out
    }
}

fn issue(line: u32, column: u32, severity: Severity, code: &str, message: String) -> Issue {
    Issue { line, column, end_column: None, severity, code: code.into(), message }
}

fn read_override<T: serde::de::DeserializeOwned>(p: &Path) -> Result<Option<T>> {
    match std::fs::read(p) {
        Ok(b) => serde_json::from_slice(&b).map(Some).map_err(|e| FilesError::Schema(p.display().to_string(), e.to_string())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(FilesError::io(p)(e)),
    }
}

/// Checks a raw value against a setting definition. `Err((code, message))`.
pub fn check_value(def: &SettingDef, raw: &str) -> std::result::Result<(), (&'static str, String)> {
    match def.value_type {
        ValueType::Bool => {
            if !matches!(raw, "true" | "false") {
                return Err(("schema.bad_type", format!("{} must be true or false", def.path)));
            }
        }
        ValueType::Int | ValueType::Float | ValueType::Enum => {
            let v: f64 = raw.trim().parse().map_err(|_| ("schema.bad_type", format!("{} must be a number", def.path)))?;
            if def.value_type == ValueType::Int && v.fract() != 0.0 {
                return Err(("schema.bad_type", format!("{} must be a whole number", def.path)));
            }
            if def.value_type == ValueType::Enum && !def.options.is_empty() && !def.options.iter().any(|o| o.value == raw.trim()) {
                return Err(("schema.out_of_range", format!("{} = {raw} is not one of the known values", def.path)));
            }
            if def.min.is_some_and(|m| v < m) || def.max.is_some_and(|m| v > m) {
                return Err(("schema.out_of_range", format!("{} = {raw} is outside {:?} – {:?}", def.path, def.min, def.max)));
            }
        }
        ValueType::String => {}
    }
    Ok(())
}

/// Formats a value the way the game writes it (floats with 6 decimals, as in the real file).
pub fn format_value(def: &SettingDef, raw: &str) -> String {
    match def.value_type {
        ValueType::Float => raw.trim().parse::<f64>().map(|v| format!("{v:.6}")).unwrap_or_else(|_| raw.to_string()),
        ValueType::Int | ValueType::Enum => raw.trim().parse::<f64>().map(|v| format!("{}", v as i64)).unwrap_or_else(|_| raw.to_string()),
        _ => raw.trim().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_schemas_parse_and_are_consistent() {
        let s = Schemas::embedded();
        assert!(s.gta5.keys.len() >= 40, "{}", s.gta5.keys.len());
        for k in &s.gta5.keys {
            assert!(s.gta5.groups.iter().any(|g| g.id == k.group), "{} has unknown group {}", k.path, k.group);
            if k.value_type == ValueType::Enum {
                assert!(!k.options.is_empty(), "{} enum without options", k.path);
            }
            if let Some(d) = &k.default {
                assert!(check_value(k, d).is_ok(), "{} default {d} fails its own rule", k.path);
            }
            if let (Some(a), Some(b)) = (k.min, k.max) {
                assert!(a <= b, "{}", k.path);
            }
        }
        assert!(!s.vs.keys.is_empty());
        for k in &s.vs.keys {
            if let Some(c) = &k.category {
                assert!(s.vs.categories.iter().any(|x| &x.id == c), "{} has unknown category {c}", k.key);
            }
        }
    }

    #[test]
    fn real_settings_file_has_no_schema_warnings() {
        // Copy of the user's gta5_settings.xml (findings/files.md §2), unchanged.
        let t = include_str!("../tests/data/gta5_settings.xml");
        let s = Schemas::embedded();
        let i = s.check_gta5_settings(t);
        assert!(i.is_empty(), "{i:#?}");
    }

    #[test]
    fn real_visualsettings_validates() {
        let s = Schemas::embedded();
        assert!(s.vs.keys.len() > 1000, "{}", s.vs.keys.len());
        assert_eq!(s.vs.category_of("car.siren.something"), "sirens");
        assert_eq!(s.vs.safe_range("emissive.night.start.time"), Some((0.0, 24.0)));
        // Every key the editor shows has a category and a description.
        for k in &s.vs.keys {
            assert!(k.category.is_some() && !k.description.en.is_empty(), "{}", k.key);
        }
        // Byte copy of update.rpf → common/data/visualsettings.dat (GTA V Legacy 1.0.3889), the schema's
        // source. Rockstar's file is not committed (tests/data/.gitignore): extract it with gtaformats to run this.
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/visualsettings.dat");
        let Ok(t) = std::fs::read_to_string(&p) else {
            eprintln!("skipped: {} not present", p.display());
            return;
        };
        let t = t.as_str();
        let schema_issues = s.check_visualsettings(t);
        assert!(schema_issues.is_empty(), "{schema_issues:#?}");
        let r = crate::validate::validate("visualsettings.dat", crate::text::FileKind::VisualSettings, t, &s);
        assert_eq!(r.errors, 0, "{:#?}", r.issues);
    }

    #[test]
    fn value_checks() {
        let s = Schemas::embedded();
        let lod = s.setting("graphics/LodScale").unwrap();
        assert!(check_value(lod, "0.5").is_ok());
        assert!(check_value(lod, "abc").is_err());
        assert_eq!(format_value(lod, "0.5"), "0.500000");
        let fxaa = s.setting("graphics/FXAA_Enabled").unwrap();
        assert!(check_value(fxaa, "1").is_err());
        assert!(check_value(fxaa, "true").is_ok());
        let tq = s.setting("graphics/TextureQuality").unwrap();
        assert!(check_value(tq, "3").is_err());
        assert!(tq.vram.is_some());
    }
}
