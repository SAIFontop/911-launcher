//! `%APPDATA%\CitizenFX\gta5_settings.xml` — read and edit values without touching the rest of the file.
//!
//! The file is flat XML: `<Key value="…" />` under `<graphics>`, `<video>`, … (findings/perf.md §4).
//! Edits replace only the `value` attribute of existing keys, so unknown keys and layout survive.

use std::collections::BTreeMap;

use crate::error::{PerfError, PerfResult};

/// Graphics keys the perf section reads or writes, with their allowed range.
pub const KNOWN: &[(&str, f64, f64)] = &[
    ("TextureQuality", 0.0, 2.0),
    ("ShaderQuality", 0.0, 2.0),
    ("ShadowQuality", 0.0, 2.0),
    ("ReflectionQuality", 0.0, 3.0),
    ("ReflectionMSAA", 0.0, 8.0),
    ("WaterQuality", 0.0, 2.0),
    ("ParticleQuality", 0.0, 2.0),
    ("GrassQuality", 0.0, 3.0),
    ("PostFX", 0.0, 3.0),
    ("MSAA", 0.0, 8.0),
    ("SSAO", 0.0, 2.0),
    ("AnisotropicFiltering", 0.0, 16.0),
    ("Tessellation", 0.0, 3.0),
    ("Shadow_SoftShadows", 0.0, 5.0),
    ("LodScale", 0.0, 1.0),
    ("PedLodBias", 0.0, 1.0),
    ("VehicleLodBias", 0.0, 1.0),
    ("MaxLodScale", 0.0, 1.0),
    ("CityDensity", 0.0, 1.0),
    ("Shadow_Distance", 0.0, 1.0),
    ("ScreenWidth", 640.0, 7680.0),
    ("ScreenHeight", 480.0, 4320.0),
];

/// Parsed values of a settings file (`key → raw value string`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GtaSettings {
    pub values: BTreeMap<String, String>,
}

impl GtaSettings {
    pub fn parse(xml: &str) -> GtaSettings {
        let mut values = BTreeMap::new();
        let mut rest = xml;
        while let Some(i) = rest.find('<') {
            rest = &rest[i + 1..];
            let end = rest.find('>').unwrap_or(rest.len());
            let tag = &rest[..end];
            if let Some((name, attrs)) = tag.split_once(char::is_whitespace) {
                if !name.starts_with(['/', '?', '!']) {
                    if let Some(v) = attr_value(attrs, "value") {
                        values.insert(name.to_string(), v.to_string());
                    }
                }
            }
            rest = &rest[end.min(rest.len())..];
        }
        GtaSettings { values }
    }

    pub fn get_f64(&self, key: &str) -> Option<f64> {
        let v = self.values.get(key)?;
        match v.as_str() {
            "true" => Some(1.0),
            "false" => Some(0.0),
            s => s.parse().ok(),
        }
    }

    pub fn get_i(&self, key: &str) -> Option<i64> {
        self.get_f64(key).map(|v| v.round() as i64)
    }
}

fn attr_value<'a>(attrs: &'a str, name: &str) -> Option<&'a str> {
    let pat = format!("{name}=\"");
    let i = attrs.find(&pat)? + pat.len();
    let j = attrs[i..].find('"')? + i;
    Some(&attrs[i..j])
}

/// Formats a value like the game does: integers plain, floats with 6 decimals, booleans as words.
pub fn format_value(previous: &str, v: f64) -> String {
    if previous == "true" || previous == "false" {
        return if v >= 0.5 { "true".into() } else { "false".into() };
    }
    if previous.contains('.') {
        format!("{v:.6}")
    } else {
        format!("{}", v.round() as i64)
    }
}

/// Returns `xml` with `changes` applied. Every key must already exist in the file (the game writes
/// all keys; a missing key means a file we do not understand, so nothing is written).
pub fn apply_changes(xml: &str, changes: &BTreeMap<String, f64>) -> PerfResult<String> {
    let mut out = xml.to_string();
    for (key, v) in changes {
        if let Some((_, lo, hi)) = KNOWN.iter().find(|(k, _, _)| k == key) {
            if !(*lo..=*hi).contains(v) {
                return Err(PerfError::SettingsFile(format!("{key}={v} out of range {lo}..{hi}")));
            }
        }
        let open = format!("<{key} ");
        let start = out.find(&open).ok_or_else(|| PerfError::SettingsFile(format!("key {key} not found")))?;
        let tag_end = out[start..].find('>').map(|e| e + start).ok_or_else(|| PerfError::SettingsFile(format!("tag {key} not closed")))?;
        let tag = &out[start..tag_end];
        let vpos = tag.find("value=\"").ok_or_else(|| PerfError::SettingsFile(format!("{key} has no value")))? + 7;
        let vend = tag[vpos..].find('"').ok_or_else(|| PerfError::SettingsFile(format!("{key} value not closed")))? + vpos;
        let prev = tag[vpos..vend].to_string();
        let new_val = format_value(&prev, *v);
        out.replace_range(start + vpos..start + vend, &new_val);
    }
    Ok(out)
}

/// `true` if every change is already the file's value (within float noise).
pub fn matches(s: &GtaSettings, changes: &BTreeMap<String, f64>) -> bool {
    changes.iter().all(|(k, v)| s.get_f64(k).is_some_and(|cur| (cur - v).abs() < 1e-4))
}

#[cfg(test)]
pub(crate) const SAMPLE: &str = include_str!("../tests/data/gta5_settings.xml");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_edit_keep_the_rest() {
        let s = GtaSettings::parse(SAMPLE);
        assert_eq!(s.get_i("TextureQuality"), Some(0));
        assert_eq!(s.get_f64("LodScale"), Some(0.8));
        assert_eq!(s.get_i("Windowed"), Some(2));
        assert_eq!(s.get_f64("FXAA_Enabled"), Some(1.0));
        assert_eq!(s.values.get("configSource"), None, "element text, not a value attribute");

        let mut ch = BTreeMap::new();
        ch.insert("TextureQuality".to_string(), 2.0);
        ch.insert("LodScale".to_string(), 1.0);
        let out = apply_changes(SAMPLE, &ch).unwrap();
        assert!(out.contains("<TextureQuality value=\"2\" />"));
        assert!(out.contains("<LodScale value=\"1.000000\" />"));
        // Everything else is byte-identical.
        let undo: BTreeMap<String, f64> = [("TextureQuality".to_string(), 0.0), ("LodScale".to_string(), 0.8)].into();
        assert_eq!(apply_changes(&out, &undo).unwrap(), SAMPLE);
        assert!(matches(&GtaSettings::parse(&out), &ch));
    }

    #[test]
    fn refuses_unknown_or_out_of_range() {
        let ch: BTreeMap<String, f64> = [("NoSuchKey".to_string(), 1.0)].into();
        assert!(apply_changes(SAMPLE, &ch).is_err());
        let ch: BTreeMap<String, f64> = [("TextureQuality".to_string(), 9.0)].into();
        assert!(apply_changes(SAMPLE, &ch).is_err());
    }
}
