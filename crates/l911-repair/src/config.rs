//! Config files: `CitizenFX.ini` (`IVPath`), `gta5_settings.xml` (XML + value ranges from
//! `schemas/gta5_settings.json`), `fivem.cfg` (parses as a console script).
//! Validators work on bytes so they can also judge a stored backup copy.

use quick_xml::events::Event;
use quick_xml::Reader;
use serde::Deserialize;
use std::collections::BTreeMap;

// ---------------------------------------------------------------- CitizenFX.ini

/// Line ending used by a text (`\r\n` when any CRLF is present).
pub fn line_ending(text: &str) -> &'static str {
    if text.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

/// Sets `[Game] IVPath=<path>`, keeping every other line and the file's line endings.
pub fn set_iv_path(ini: &str, path: &str) -> String {
    let nl = line_ending(ini);
    let mut lines: Vec<String> = ini.lines().map(str::to_string).collect();
    let mut section = String::new();
    let mut game_header: Option<usize> = None;
    for (i, line) in lines.iter_mut().enumerate() {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') {
            section = t[1..t.len() - 1].trim().to_ascii_lowercase();
            if section == "game" {
                game_header = Some(i);
            }
            continue;
        }
        if section == "game" && t.split('=').next().is_some_and(|k| k.trim().eq_ignore_ascii_case("IVPath")) {
            *line = format!("IVPath={path}");
            return lines.join(nl) + if ini.ends_with('\n') { nl } else { "" };
        }
    }
    match game_header {
        Some(i) => lines.insert(i + 1, format!("IVPath={path}")),
        None => {
            lines.insert(0, format!("IVPath={path}"));
            lines.insert(0, "[Game]".into());
        }
    }
    lines.join(nl) + nl
}

// ---------------------------------------------------------------- gta5_settings.xml

#[derive(Debug, Clone, Deserialize)]
pub struct SchemaFile {
    pub keys: Vec<SchemaKey>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SchemaKey {
    pub path: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub min: Option<f64>,
    pub max: Option<f64>,
    #[serde(default)]
    pub options: Vec<SchemaOption>,
    pub default: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SchemaOption {
    pub value: String,
}

pub const BUNDLED_SCHEMA: &str = include_str!("../../../schemas/gta5_settings.json");

pub fn schema() -> Vec<SchemaKey> {
    serde_json::from_str::<SchemaFile>(BUNDLED_SCHEMA).map(|s| s.keys).unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq)]
pub struct OutOfRange {
    pub path: String,
    pub value: String,
    /// What the fix writes.
    pub fixed: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SettingsVerdict {
    Ok,
    Malformed(String),
    OutOfRange(Vec<OutOfRange>),
}

/// `path` → value (`value` attribute, or the text for text nodes), below `<Settings>`.
pub fn read_settings(bytes: &[u8]) -> Result<BTreeMap<String, String>, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "not UTF-8".to_string())?;
    if text.trim().is_empty() {
        return Err("empty file".into());
    }
    let mut r = Reader::from_str(text);
    r.config_mut().trim_text(true);
    let mut stack: Vec<String> = Vec::new();
    let mut out = BTreeMap::new();
    let mut root_seen = false;
    loop {
        match r.read_event() {
            Ok(Event::Start(e)) => {
                let name = e.name().as_ref().to_string();
                if stack.is_empty() {
                    if root_seen || name != "Settings" {
                        return Err(format!("unexpected root <{name}>"));
                    }
                    root_seen = true;
                }
                stack.push(name);
            }
            Ok(Event::Empty(e)) => {
                if stack.is_empty() {
                    return Err("no <Settings> root".into());
                }
                let name = e.name().as_ref().to_string();
                let mut path = stack[1..].to_vec();
                path.push(name);
                for a in e.attributes() {
                    let a = a.map_err(|e| e.to_string())?;
                    if a.key.as_ref() == "value" {
                        out.insert(path.join("/"), a.value.to_string());
                    }
                }
            }
            Ok(Event::Text(t)) => {
                if stack.len() >= 2 {
                    let v = t.into_inner().trim().to_string();
                    out.insert(stack[1..].join("/"), v);
                }
            }
            Ok(Event::End(_)) => {
                stack.pop();
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(e.to_string()),
            _ => {}
        }
    }
    if !root_seen {
        return Err("no <Settings> root".into());
    }
    if !stack.is_empty() {
        return Err(format!("<{}> is not closed", stack.last().unwrap()));
    }
    Ok(out)
}

fn fix_value(k: &SchemaKey, v: &str) -> Option<String> {
    match k.kind.as_str() {
        "bool" => (!(v == "true" || v == "false")).then(|| k.default.clone().unwrap_or_else(|| "false".into())),
        "int" | "enum" => {
            let n: Option<i64> = v.trim().parse().ok();
            if k.kind == "enum" && !k.options.is_empty() {
                if k.options.iter().any(|o| o.value == v.trim()) {
                    return None;
                }
                // Nearest allowed option (or the default when the value is not a number).
                return Some(match n {
                    Some(n) => k
                        .options
                        .iter()
                        .filter_map(|o| o.value.parse::<i64>().ok())
                        .min_by_key(|o| (o - n).abs())
                        .map(|o| o.to_string())
                        .unwrap_or_else(|| k.default.clone().unwrap_or_default()),
                    None => k.default.clone().unwrap_or_default(),
                });
            }
            let Some(n) = n else { return Some(k.default.clone().unwrap_or_default()) };
            let (lo, hi) = (k.min.map(|m| m as i64).unwrap_or(i64::MIN), k.max.map(|m| m as i64).unwrap_or(i64::MAX));
            (n < lo || n > hi).then(|| n.clamp(lo, hi).to_string())
        }
        "float" => {
            let Ok(f) = v.trim().parse::<f64>() else { return Some(k.default.clone().unwrap_or_default()) };
            let (lo, hi) = (k.min.unwrap_or(f64::MIN), k.max.unwrap_or(f64::MAX));
            (!f.is_finite() || f < lo || f > hi).then(|| format!("{:.6}", if f.is_finite() { f.clamp(lo, hi) } else { lo.max(0.0) }))
        }
        _ => None,
    }
}

pub fn validate_settings(bytes: &[u8], schema: &[SchemaKey]) -> SettingsVerdict {
    let values = match read_settings(bytes) {
        Ok(v) => v,
        Err(e) => return SettingsVerdict::Malformed(e),
    };
    let mut bad = Vec::new();
    for k in schema {
        if let Some(v) = values.get(&k.path) {
            if let Some(fixed) = fix_value(k, v) {
                if !fixed.is_empty() {
                    bad.push(OutOfRange { path: k.path.clone(), value: v.clone(), fixed });
                }
            }
        }
    }
    if bad.is_empty() {
        SettingsVerdict::Ok
    } else {
        SettingsVerdict::OutOfRange(bad)
    }
}

/// Rewrites only the `value="…"` of the listed keys; every other byte stays as it was.
pub fn clamp_settings(text: &str, fixes: &[OutOfRange]) -> String {
    let mut out = text.to_string();
    for f in fixes {
        let mut parts = f.path.rsplitn(2, '/');
        let key = parts.next().unwrap_or_default();
        let parent = parts.next();
        let from = parent.and_then(|p| out.find(&format!("<{}>", p.rsplit('/').next().unwrap_or(p)))).unwrap_or(0);
        let needle = format!("<{key} value=\"{}\"", f.value);
        if let Some(pos) = out[from..].find(&needle).map(|p| p + from) {
            out.replace_range(pos..pos + needle.len(), &format!("<{key} value=\"{}\"", f.fixed));
        }
    }
    out
}

// ---------------------------------------------------------------- fivem.cfg

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CfgVerdict {
    Ok { lines: u32 },
    /// FiveM writes the file again when it exits.
    Empty,
    Broken(String),
}

pub fn validate_cfg(bytes: &[u8]) -> CfgVerdict {
    if bytes.is_empty() {
        return CfgVerdict::Empty;
    }
    if bytes.contains(&0) {
        return CfgVerdict::Broken("contains NUL bytes (binary data)".into());
    }
    let Ok(text) = std::str::from_utf8(bytes) else { return CfgVerdict::Broken("not UTF-8 text".into()) };
    let (mut commands, mut bad) = (0u32, 0u32);
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("//") && !l.starts_with('#')) {
        let word = line.split_whitespace().next().unwrap_or_default();
        if !word.is_empty() && word.chars().all(|c| c.is_ascii_alphanumeric() || "_+-.:".contains(c)) {
            commands += 1;
        } else {
            bad += 1;
        }
    }
    if commands == 0 {
        return CfgVerdict::Broken("no console command found".into());
    }
    if bad * 2 > commands {
        return CfgVerdict::Broken(format!("{bad} of {} lines are not commands", bad + commands));
    }
    CfgVerdict::Ok { lines: commands }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REAL_SHAPE: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n\r\n<Settings>\r\n  <version value=\"27\" />\r\n  <configSource>SMC_AUTO</configSource>\r\n  <graphics>\r\n    <Tessellation value=\"1\" />\r\n    <LodScale value=\"0.800000\" />\r\n    <TextureQuality value=\"2\" />\r\n    <MSAA value=\"0\" />\r\n    <FXAA_Enabled value=\"true\" />\r\n  </graphics>\r\n  <video>\r\n    <ScreenWidth value=\"1920\" />\r\n    <Windowed value=\"2\" />\r\n  </video>\r\n  <VideoCardDescription>NVIDIA GeForce RTX 4060 Laptop GPU</VideoCardDescription>\r\n</Settings>\r\n";

    #[test]
    fn schema_loads() {
        let s = schema();
        assert!(s.len() >= 50);
        assert!(s.iter().any(|k| k.path == "graphics/TextureQuality"));
    }

    #[test]
    fn real_shape_is_ok() {
        let v = read_settings(REAL_SHAPE.as_bytes()).unwrap();
        assert_eq!(v["graphics/LodScale"], "0.800000");
        assert_eq!(v["VideoCardDescription"], "NVIDIA GeForce RTX 4060 Laptop GPU");
        assert_eq!(validate_settings(REAL_SHAPE.as_bytes(), &schema()), SettingsVerdict::Ok);
    }

    #[test]
    fn out_of_range_values_are_clamped_and_nothing_else_moves() {
        let broken = REAL_SHAPE
            .replace("<LodScale value=\"0.800000\"", "<LodScale value=\"4.500000\"")
            .replace("<TextureQuality value=\"2\"", "<TextureQuality value=\"7\"")
            .replace("<MSAA value=\"0\"", "<MSAA value=\"3\"");
        let SettingsVerdict::OutOfRange(bad) = validate_settings(broken.as_bytes(), &schema()) else { panic!() };
        let fixed: Vec<(&str, &str)> = bad.iter().map(|b| (b.path.as_str(), b.fixed.as_str())).collect();
        assert_eq!(fixed, vec![("graphics/TextureQuality", "2"), ("graphics/MSAA", "2"), ("graphics/LodScale", "1.000000")]);
        let out = clamp_settings(&broken, &bad);
        assert_eq!(validate_settings(out.as_bytes(), &schema()), SettingsVerdict::Ok);
        assert_eq!(out.len(), broken.len(), "only the values changed");
        assert!(out.contains("\r\n  <configSource>SMC_AUTO</configSource>\r\n"));
    }

    #[test]
    fn malformed_is_detected() {
        assert!(matches!(validate_settings(b"", &schema()), SettingsVerdict::Malformed(_)));
        assert!(matches!(validate_settings(b"<Settings><graphics>", &schema()), SettingsVerdict::Malformed(_)));
        assert!(matches!(validate_settings(b"<Other/>", &schema()), SettingsVerdict::Malformed(_)));
        assert!(matches!(validate_settings(&[0xff, 0xfe, 0x00], &schema()), SettingsVerdict::Malformed(_)));
    }

    #[test]
    fn cfg_validation() {
        let real = b"// generated by CitizenFX\r\nunbindall\r\nrbind vrp KEYBOARD BACK \"CANCELNUI\"\r\nseta profile_sfxVolume \"10\"\r\n";
        assert_eq!(validate_cfg(real), CfgVerdict::Ok { lines: 3 });
        assert_eq!(validate_cfg(b""), CfgVerdict::Empty);
        assert!(matches!(validate_cfg(b"seta a 1\0\0\0"), CfgVerdict::Broken(_)));
        assert!(matches!(validate_cfg(&[0xc3, 0x28, 0x41]), CfgVerdict::Broken(_)));
        assert!(matches!(validate_cfg("€€€ ### \n¤¤ x\n".as_bytes()), CfgVerdict::Broken(_)));
    }

    #[test]
    fn iv_path_edit_keeps_the_rest() {
        let ini = "[Game]\r\nIVPath=C:\\Old\r\nDefaultBuild=3258\r\nUpdateChannel=beta\r\n";
        let out = set_iv_path(ini, "D:\\GTA V");
        assert_eq!(out, "[Game]\r\nIVPath=D:\\GTA V\r\nDefaultBuild=3258\r\nUpdateChannel=beta\r\n");
        assert_eq!(set_iv_path("[Game]\nDefaultBuild=1\n", "X"), "[Game]\nIVPath=X\nDefaultBuild=1\n");
        assert_eq!(set_iv_path("", "X"), "[Game]\nIVPath=X\n");
    }
}
