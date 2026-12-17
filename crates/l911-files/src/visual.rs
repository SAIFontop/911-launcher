//! Visual editors (SYSTEM.md 2.2 "المحررات البصرية").
//!
//! Each format is parsed into entries that remember the **byte span** of their value. A change
//! replaces only those bytes, so comments, order, spacing, line endings and every other byte of
//! the file stay exactly as they were. A key that is not in the file is inserted next to its
//! siblings with the same indentation and line ending.

use crate::error::{FilesError, Result};
use crate::schema::{check_value, format_value, Schemas};
use crate::validate::{cfg_tokens, line_col, parse_number, vs_parse_line};
use quick_xml::events::Event;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum VisualKind {
    /// `%APPDATA%\CitizenFX\gta5_settings.xml`
    Gta5Settings,
    /// `FiveM.app\citizen\common\data\visualsettings.dat`
    Visualsettings,
    /// `%APPDATA%\CitizenFX\fivem.cfg`
    FivemCfg,
    /// `FiveM.app\CitizenFX.ini`
    CitizenfxIni,
}

/// One value as the visual editor shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct VisualEntry {
    /// gta5_settings: `graphics/LodScale`; visualsettings: the key; fivem.cfg: `convar:<name>` or
    /// `bind:<line>`; CitizenFX.ini: `Game/UpdateChannel`.
    pub key: String,
    pub value: String,
    pub line: u32,
    /// fivem.cfg binds: `[command, resource?, device, key, action]`; visualsettings: category id.
    pub extra: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct VisualChange {
    pub key: String,
    pub value: String,
}

// ------------------------------------------------------------------ helpers

#[derive(Debug, Clone, PartialEq)]
pub struct Spanned {
    pub key: String,
    pub value: String,
    pub line: u32,
    pub column: u32,
    /// Byte range of the value in the whole text.
    pub span: (usize, usize),
}

fn eol_of(text: &str) -> &'static str {
    if text.contains("\r\n") || !text.contains('\n') {
        "\r\n"
    } else {
        "\n"
    }
}

fn apply_spans(text: &str, mut edits: Vec<((usize, usize), String)>) -> String {
    edits.sort_by_key(|e| std::cmp::Reverse(e.0 .0));
    let mut out = text.to_string();
    for ((s, e), v) in edits {
        out.replace_range(s..e, &v);
    }
    out
}

fn xml_escape(v: &str) -> String {
    v.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn xml_unescape(v: &str) -> String {
    quick_xml::escape::unescape(v).map(|c| c.into_owned()).unwrap_or_else(|_| v.to_string())
}

/// (name, value byte range relative to `tag`) of each attribute in a raw start tag `<name a="b" …>`.
fn tag_attrs(tag: &str) -> Vec<(String, (usize, usize))> {
    let b = tag.as_bytes();
    let mut i = 1;
    while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'/' && b[i] != b'>' {
        i += 1;
    }
    let mut out = Vec::new();
    loop {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() || b[i] == b'/' || b[i] == b'>' {
            break;
        }
        let ns = i;
        while i < b.len() && b[i] != b'=' && !b[i].is_ascii_whitespace() && b[i] != b'>' {
            i += 1;
        }
        let name = tag[ns..i].to_string();
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() || b[i] != b'=' {
            break;
        }
        i += 1;
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() || (b[i] != b'"' && b[i] != b'\'') {
            break;
        }
        let q = b[i];
        let vs = i + 1;
        let Some(rel) = tag[vs..].bytes().position(|c| c == q) else { break };
        out.push((name, (vs, vs + rel)));
        i = vs + rel + 1;
    }
    out
}

// ------------------------------------------------------------------ gta5_settings.xml

/// Flat entries of a settings XML: `<X value="…"/>` (value attribute) and leaf `<X>text</X>`,
/// keyed by their element path below the root.
pub fn parse_xml_settings(text: &str) -> Result<Vec<Spanned>> {
    let mut reader = quick_xml::Reader::from_str(text);
    reader.config_mut().trim_text(false);
    let mut path: Vec<String> = Vec::new();
    // For the innermost open element: (content start, saw child element)
    let mut open: Vec<(usize, bool)> = Vec::new();
    let mut out = Vec::new();
    loop {
        let start = reader.buffer_position() as usize;
        let ev = reader.read_event().map_err(|e| FilesError::Visual(format!("XML: {e}")))?;
        let end = reader.buffer_position() as usize;
        match ev {
            Event::Eof => break,
            Event::Start(e) => {
                if let Some(o) = open.last_mut() {
                    o.1 = true;
                }
                let name = e.name().as_ref().to_string();
                path.push(name);
                open.push((end, false));
                push_value_attr(text, start, end, &path, &mut out);
            }
            Event::Empty(e) => {
                if let Some(o) = open.last_mut() {
                    o.1 = true;
                }
                let name = e.name().as_ref().to_string();
                path.push(name);
                push_value_attr(text, start, end, &path, &mut out);
                path.pop();
            }
            Event::End(_) => {
                if let Some((content_start, had_child)) = open.pop() {
                    let has_attr_entry = out.last().is_some_and(|s: &Spanned| s.key == key_of(&path) && s.span.0 < content_start);
                    if !had_child && !has_attr_entry && path.len() > 1 {
                        let raw = &text[content_start..start];
                        if !raw.trim().is_empty() {
                            let (line, column) = line_col(text, content_start);
                            out.push(Spanned { key: key_of(&path), value: xml_unescape(raw), line, column, span: (content_start, start) });
                        }
                    }
                }
                path.pop();
            }
            _ => {}
        }
    }
    Ok(out)
}

fn key_of(path: &[String]) -> String {
    path.iter().skip(1).cloned().collect::<Vec<_>>().join("/")
}

fn push_value_attr(text: &str, start: usize, end: usize, path: &[String], out: &mut Vec<Spanned>) {
    if path.len() < 2 {
        return;
    }
    let tag = &text[start..end];
    if let Some((_, (s, e))) = tag_attrs(tag).into_iter().find(|(n, _)| n == "value") {
        let (line, column) = line_col(text, start + s);
        out.push(Spanned { key: key_of(path), value: xml_unescape(&tag[s..e]), line, column, span: (start + s, start + e) });
    }
}

pub fn apply_xml_settings(text: &str, changes: &[VisualChange], schemas: &Schemas) -> Result<String> {
    let entries = parse_xml_settings(text)?;
    let mut edits = Vec::new();
    let mut inserts: Vec<(String, String)> = Vec::new();
    for ch in changes {
        let value = match schemas.setting(&ch.key) {
            Some(def) => {
                if def.readonly {
                    return Err(FilesError::Visual(format!("{} is written by the game", ch.key)));
                }
                check_value(def, ch.value.trim()).map_err(|(_, m)| FilesError::Visual(m))?;
                format_value(def, &ch.value)
            }
            None => ch.value.clone(),
        };
        match entries.iter().find(|e| e.key.eq_ignore_ascii_case(&ch.key)) {
            Some(e) => edits.push((e.span, xml_escape(&value))),
            None => inserts.push((ch.key.clone(), value)),
        }
    }
    let mut out = apply_spans(text, edits);
    for (key, value) in inserts {
        out = insert_xml_setting(&out, &key, &value)?;
    }
    Ok(out)
}

/// Inserts `<Leaf value="v" />` before the closing tag of its parent element, indented like the
/// last child. The parent must exist.
fn insert_xml_setting(text: &str, key: &str, value: &str) -> Result<String> {
    let (parent, leaf) = key.rsplit_once('/').unwrap_or(("", key));
    let mut reader = quick_xml::Reader::from_str(text);
    reader.config_mut().trim_text(false);
    let mut path: Vec<String> = Vec::new();
    loop {
        let start = reader.buffer_position() as usize;
        match reader.read_event().map_err(|e| FilesError::Visual(format!("XML: {e}")))? {
            Event::Eof => break,
            Event::Start(e) => path.push(e.name().as_ref().to_string()),
            Event::End(_) => {
                if key_of(&path).eq_ignore_ascii_case(parent) {
                    let eol = eol_of(text);
                    let line_start = text[..start].rfind('\n').map(|i| i + 1).unwrap_or(0);
                    let closing_indent = &text[line_start..start];
                    let only_ws = closing_indent.chars().all(|c| c == ' ' || c == '\t');
                    // Indentation of the previous non-empty line (a sibling) or closing indent + 2 spaces.
                    let before = text[..line_start].trim_end_matches(['\r', '\n']);
                    let prev_line = &before[before.rfind('\n').map(|i| i + 1).unwrap_or(0)..];
                    let child_indent: String = prev_line.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
                    let child_indent = if child_indent.len() > closing_indent.len() { child_indent } else { format!("{closing_indent}  ") };
                    let element = format!("<{leaf} value=\"{}\" />", xml_escape(value));
                    let mut out = String::with_capacity(text.len() + element.len() + 8);
                    if only_ws {
                        out.push_str(&text[..line_start]);
                        out.push_str(&child_indent);
                        out.push_str(&element);
                        out.push_str(eol);
                        out.push_str(&text[line_start..]);
                    } else {
                        out.push_str(&text[..start]);
                        out.push_str(&element);
                        out.push_str(&text[start..]);
                    }
                    return Ok(out);
                }
                path.pop();
            }
            _ => {}
        }
    }
    Err(FilesError::Visual(format!("no <{}> element to add {leaf} to", if parent.is_empty() { "root" } else { parent })))
}

// ------------------------------------------------------------------ visualsettings.dat

pub fn parse_vs(text: &str) -> Vec<Spanned> {
    let mut out = Vec::new();
    let mut off = 0;
    for (i, raw) in text.split('\n').enumerate() {
        let line = raw.trim_end_matches('\r');
        if let Some(p) = vs_parse_line(line) {
            if let (Some(first), Some(last)) = (p.values.first(), p.values.last()) {
                let (s, e) = (off + first.1, off + last.2);
                out.push(Spanned { key: p.key, value: text[s..e].to_string(), line: i as u32 + 1, column: p.key_col, span: (s, e) });
            }
        }
        off += raw.len() + 1;
    }
    out
}

pub fn apply_vs(text: &str, changes: &[VisualChange]) -> Result<String> {
    let entries = parse_vs(text);
    let mut edits = Vec::new();
    let mut appends = Vec::new();
    for ch in changes {
        let v = ch.value.trim();
        if v.is_empty() || !v.split_whitespace().all(|t| parse_number(t).is_some()) {
            return Err(FilesError::Visual(format!("{}: {v:?} is not a number", ch.key)));
        }
        if ch.key.is_empty() || ch.key.contains(char::is_whitespace) || ch.key.starts_with('#') {
            return Err(FilesError::Visual(format!("bad key {:?}", ch.key)));
        }
        // Every occurrence: the game reads the file top to bottom, the last one would win otherwise.
        let hits: Vec<&Spanned> = entries.iter().filter(|e| e.key.eq_ignore_ascii_case(&ch.key)).collect();
        if hits.is_empty() {
            appends.push(format!("{}\t\t{}", ch.key, v));
        }
        for e in hits {
            edits.push((e.span, v.to_string()));
        }
    }
    let mut out = apply_spans(text, edits);
    if !appends.is_empty() {
        let eol = eol_of(text);
        if !out.is_empty() && !out.ends_with('\n') {
            out.push_str(eol);
        }
        for a in appends {
            out.push_str(&a);
            out.push_str(eol);
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------ fivem.cfg

pub fn parse_cfg(text: &str) -> Vec<(VisualEntry, Option<(usize, usize)>)> {
    let mut out = Vec::new();
    let mut off = 0;
    for (i, raw) in text.split('\n').enumerate() {
        let line = raw.trim_end_matches('\r');
        if let Ok(toks) = cfg_tokens(line) {
            if let Some(cmd) = toks.first() {
                let c = cmd.text.to_lowercase();
                let ln = i as u32 + 1;
                match c.as_str() {
                    "seta" | "set" | "sets" | "setr" if toks.len() >= 3 => {
                        let v = &toks[2];
                        // Span of the value without its quotes.
                        let span = if v.quoted { (off + v.start + 1, off + v.end - 1) } else { (off + v.start, off + v.end) };
                        out.push((
                            VisualEntry { key: format!("convar:{}", toks[1].text), value: v.text.clone(), line: ln, extra: vec![c.clone()] },
                            Some(span),
                        ));
                    }
                    "bind" if toks.len() >= 4 => out.push((
                        VisualEntry {
                            key: format!("bind:{ln}"),
                            value: toks[3].text.clone(),
                            line: ln,
                            extra: vec![c.clone(), String::new(), toks[1].text.clone(), toks[2].text.clone(), toks[3].text.clone()],
                        },
                        None,
                    )),
                    "rbind" if toks.len() >= 5 => out.push((
                        VisualEntry {
                            key: format!("bind:{ln}"),
                            value: toks[4].text.clone(),
                            line: ln,
                            extra: vec![c.clone(), toks[1].text.clone(), toks[2].text.clone(), toks[3].text.clone(), toks[4].text.clone()],
                        },
                        None,
                    )),
                    _ => {}
                }
            }
        }
        off += raw.len() + 1;
    }
    out
}

pub fn apply_cfg(text: &str, changes: &[VisualChange]) -> Result<String> {
    let entries = parse_cfg(text);
    let mut edits = Vec::new();
    let mut appends = Vec::new();
    for ch in changes {
        let Some(name) = ch.key.strip_prefix("convar:") else {
            return Err(FilesError::Visual(format!("{} cannot be edited here", ch.key)));
        };
        if ch.value.contains(['"', '\r', '\n']) || name.is_empty() || name.contains(['"', ' ', '\t']) {
            return Err(FilesError::Visual(format!("{}: quotes and line breaks are not allowed", ch.key)));
        }
        let hits: Vec<_> = entries.iter().filter(|(e, _)| e.key.eq_ignore_ascii_case(&ch.key)).collect();
        if hits.is_empty() {
            appends.push(format!("seta \"{name}\" \"{}\"", ch.value));
        }
        for (_, span) in hits {
            if let Some(s) = span {
                edits.push((*s, ch.value.clone()));
            }
        }
    }
    let mut out = apply_spans(text, edits);
    if !appends.is_empty() {
        let eol = eol_of(text);
        if !out.is_empty() && !out.ends_with('\n') {
            out.push_str(eol);
        }
        for a in appends {
            out.push_str(&a);
            out.push_str(eol);
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------ CitizenFX.ini

pub fn parse_ini(text: &str) -> Vec<Spanned> {
    let mut out = Vec::new();
    let mut section = String::new();
    let mut off = 0;
    for (i, raw) in text.split('\n').enumerate() {
        let line = raw.trim_end_matches('\r');
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') {
            section = t[1..t.len() - 1].trim().to_string();
        } else if !t.is_empty() && !t.starts_with(';') && !t.starts_with('#') {
            if let Some(eq) = line.find('=') {
                let key = line[..eq].trim();
                let rest = &line[eq + 1..];
                let lead = rest.len() - rest.trim_start().len();
                let vs = eq + 1 + lead;
                let ve = eq + 1 + rest.trim_end().len();
                let ve = ve.max(vs);
                let (l, c) = (i as u32 + 1, line[..vs].chars().count() as u32 + 1);
                out.push(Spanned { key: format!("{section}/{key}"), value: line[vs..ve].to_string(), line: l, column: c, span: (off + vs, off + ve) });
            }
        }
        off += raw.len() + 1;
    }
    out
}

pub fn apply_ini(text: &str, changes: &[VisualChange]) -> Result<String> {
    let entries = parse_ini(text);
    let mut edits = Vec::new();
    let mut out_inserts: Vec<(String, String, String)> = Vec::new();
    for ch in changes {
        if ch.value.contains(['\r', '\n']) {
            return Err(FilesError::Visual(format!("{}: line breaks are not allowed", ch.key)));
        }
        let Some((section, key)) = ch.key.split_once('/') else {
            return Err(FilesError::Visual(format!("{} must be Section/Key", ch.key)));
        };
        if key.lower_eq("poolsizesincrease") && serde_json::from_str::<serde_json::Value>(&ch.value).is_err() {
            return Err(FilesError::Visual("PoolSizesIncrease must be JSON".into()));
        }
        match entries.iter().find(|e| e.key.eq_ignore_ascii_case(&ch.key)) {
            Some(e) => edits.push((e.span, ch.value.clone())),
            None => out_inserts.push((section.to_string(), key.to_string(), ch.value.clone())),
        }
    }
    let mut out = apply_spans(text, edits);
    for (section, key, value) in out_inserts {
        out = insert_ini(&out, &section, &key, &value);
    }
    Ok(out)
}

trait LowerEq {
    fn lower_eq(&self, other: &str) -> bool;
}
impl LowerEq for str {
    fn lower_eq(&self, other: &str) -> bool {
        self.eq_ignore_ascii_case(other)
    }
}

/// Appends `key=value` at the end of `[section]` (creating the section at the end if needed).
fn insert_ini(text: &str, section: &str, key: &str, value: &str) -> String {
    let eol = eol_of(text);
    let lines: Vec<&str> = text.split('\n').collect();
    let mut in_section = false;
    let mut insert_after: Option<usize> = None;
    for (i, raw) in lines.iter().enumerate() {
        let t = raw.trim();
        if t.starts_with('[') && t.ends_with(']') {
            in_section = t[1..t.len() - 1].trim().eq_ignore_ascii_case(section);
            if in_section {
                insert_after = Some(i);
            }
        } else if in_section && !t.is_empty() {
            insert_after = Some(i);
        }
    }
    match insert_after {
        Some(i) => {
            let mut out = String::new();
            for (j, raw) in lines.iter().enumerate() {
                out.push_str(raw);
                if j + 1 < lines.len() {
                    out.push('\n');
                }
                if j == i {
                    if j + 1 == lines.len() {
                        out.push_str(eol);
                    }
                    out.push_str(&format!("{key}={value}{eol}"));
                }
            }
            out
        }
        None => {
            let mut out = text.to_string();
            if !out.is_empty() && !out.ends_with('\n') {
                out.push_str(eol);
            }
            out.push_str(&format!("[{section}]{eol}{key}={value}{eol}"));
            out
        }
    }
}

// ------------------------------------------------------------------ dispatch

pub fn entries(kind: VisualKind, text: &str, schemas: &Schemas) -> Result<Vec<VisualEntry>> {
    Ok(match kind {
        VisualKind::Gta5Settings => parse_xml_settings(text)?
            .into_iter()
            .map(|s| VisualEntry { key: s.key, value: s.value, line: s.line, extra: vec![] })
            .collect(),
        VisualKind::Visualsettings => parse_vs(text)
            .into_iter()
            .map(|s| {
                let cat = schemas.vs.category_of(&s.key);
                VisualEntry { key: s.key, value: s.value, line: s.line, extra: vec![cat] }
            })
            .collect(),
        VisualKind::FivemCfg => parse_cfg(text).into_iter().map(|(e, _)| e).collect(),
        VisualKind::CitizenfxIni => parse_ini(text)
            .into_iter()
            .map(|s| VisualEntry { key: s.key, value: s.value, line: s.line, extra: vec![] })
            .collect(),
    })
}

pub fn apply(kind: VisualKind, text: &str, changes: &[VisualChange], schemas: &Schemas) -> Result<String> {
    match kind {
        VisualKind::Gta5Settings => apply_xml_settings(text, changes, schemas),
        VisualKind::Visualsettings => apply_vs(text, changes),
        VisualKind::FivemCfg => apply_cfg(text, changes),
        VisualKind::CitizenfxIni => apply_ini(text, changes),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SETTINGS: &str = include_str!("../tests/data/gta5_settings.xml");

    fn ch(k: &str, v: &str) -> VisualChange {
        VisualChange { key: k.into(), value: v.into() }
    }

    /// Only the bytes of the changed value differ; everything else is identical.
    fn assert_only_changed(before: &str, after: &str, old: &str, new: &str) {
        let pos = before.find(old).expect("old value present");
        let mut expect = before.to_string();
        expect.replace_range(pos..pos + old.len(), new);
        assert_eq!(after, expect);
    }

    #[test]
    fn xml_parse_real_file() {
        let e = parse_xml_settings(SETTINGS).unwrap();
        let lod = e.iter().find(|x| x.key == "graphics/LodScale").unwrap();
        assert_eq!(lod.value, "0.800000");
        assert_eq!(lod.line, 8);
        assert!(e.iter().any(|x| x.key == "configSource" && x.value == "SMC_AUTO"));
        assert!(e.iter().any(|x| x.key == "VideoCardDescription"));
        assert!(e.iter().any(|x| x.key == "video/ScreenWidth" && x.value == "1920"));
        assert_eq!(e.iter().filter(|x| x.key == "version").count(), 1);
    }

    #[test]
    fn xml_edit_in_place_is_byte_exact() {
        let s = Schemas::embedded();
        let out = apply_xml_settings(SETTINGS, &[ch("graphics/LodScale", "0.65")], &s).unwrap();
        assert_only_changed(SETTINGS, &out, "<LodScale value=\"0.800000\"", "<LodScale value=\"0.650000\"");
        let out = apply_xml_settings(SETTINGS, &[ch("graphics/FXAA_Enabled", "false")], &s).unwrap();
        assert_only_changed(SETTINGS, &out, "<FXAA_Enabled value=\"true\"", "<FXAA_Enabled value=\"false\"");
        // Two changes at once.
        let out = apply_xml_settings(SETTINGS, &[ch("video/VSync", "1"), ch("graphics/MSAA", "2")], &s).unwrap();
        assert!(out.contains("<VSync value=\"1\" />") && out.contains("<MSAA value=\"2\" />"));
        assert_eq!(out.len(), SETTINGS.len());
        // Invalid value refused.
        assert!(apply_xml_settings(SETTINGS, &[ch("graphics/TextureQuality", "7")], &s).is_err());
        assert!(apply_xml_settings(SETTINGS, &[ch("graphics/FXAA_Enabled", "yes")], &s).is_err());
    }

    #[test]
    fn xml_insert_missing_key_keeps_rest() {
        let s = Schemas::embedded();
        let out = apply_xml_settings(SETTINGS, &[ch("graphics/NewKey", "1")], &s).unwrap();
        let expected = SETTINGS.replace(
            "    <MotionBlurStrength value=\"0.000000\" />\r\n  </graphics>",
            "    <MotionBlurStrength value=\"0.000000\" />\r\n    <NewKey value=\"1\" />\r\n  </graphics>",
        );
        assert_eq!(out, expected);
        assert!(apply_xml_settings(SETTINGS, &[ch("nope/NewKey", "1")], &s).is_err());
    }

    const VS: &str = "#\tName\t\t\tValue\r\n#\r\n# Lights\r\ncar.headlight.day.emissive.on\t\t20.0\r\ncar.headlight.night.emissive.on\t\t15.0   # inline comment\r\nmulti.value 1.0 2.0 3.0\r\n";

    #[test]
    fn vs_edit_in_place() {
        let out = apply_vs(VS, &[ch("car.headlight.day.emissive.on", "25.5")]).unwrap();
        assert_only_changed(VS, &out, "on\t\t20.0", "on\t\t25.5");
        let out = apply_vs(VS, &[ch("car.headlight.night.emissive.on", "1")]).unwrap();
        assert_only_changed(VS, &out, "15.0   # inline", "1   # inline");
        let out = apply_vs(VS, &[ch("multi.value", "4 5 6")]).unwrap();
        assert_only_changed(VS, &out, "1.0 2.0 3.0", "4 5 6");
        let out = apply_vs(VS, &[ch("new.key", "2.0")]).unwrap();
        assert_eq!(out, format!("{VS}new.key\t\t2.0\r\n"));
        assert!(apply_vs(VS, &[ch("x", "abc")]).is_err());
        let e = parse_vs(VS);
        assert_eq!(e.len(), 3);
        assert_eq!(e[2].value, "1.0 2.0 3.0");
    }

    const CFG: &str = "// generated by CitizenFX\r\nunbindall\r\nrbind vrp KEYBOARD BACK \"CANCELNUI\"\r\nbind KEYBOARD F8 \"toggleConsole\"\r\nseta \"cl_drawFPS\" \"false\"\r\nseta \"ui_streamerMode\" \"true\"\r\n";

    #[test]
    fn cfg_parse_and_edit() {
        let e = parse_cfg(CFG);
        assert_eq!(e.len(), 4);
        assert_eq!(e[0].0.extra, vec!["rbind", "vrp", "KEYBOARD", "BACK", "CANCELNUI"]);
        assert_eq!(e[1].0.extra[3], "F8");
        let out = apply_cfg(CFG, &[ch("convar:cl_drawFPS", "true")]).unwrap();
        assert_only_changed(CFG, &out, "\"cl_drawFPS\" \"false\"", "\"cl_drawFPS\" \"true\"");
        let out = apply_cfg(CFG, &[ch("convar:new_var", "1")]).unwrap();
        assert_eq!(out, format!("{CFG}seta \"new_var\" \"1\"\r\n"));
        assert!(apply_cfg(CFG, &[ch("bind:3", "x")]).is_err());
        assert!(apply_cfg(CFG, &[ch("convar:x", "a\"b")]).is_err());
    }

    const INI: &str = "[Game]\r\nIVPath=C:\\Program Files\\GTA\r\nUpdateChannel=beta\r\nPureLevel=0\r\n";

    #[test]
    fn ini_edit_and_insert() {
        let out = apply_ini(INI, &[ch("Game/UpdateChannel", "production")]).unwrap();
        assert_only_changed(INI, &out, "UpdateChannel=beta", "UpdateChannel=production");
        let out = apply_ini(INI, &[ch("Game/DefaultBuild", "3258")]).unwrap();
        assert_eq!(out, format!("{INI}DefaultBuild=3258\r\n"));
        let mid = "[Game]\r\nA=1\r\n\r\n[Other]\r\nB=2\r\n";
        let out = apply_ini(mid, &[ch("Game/C", "3")]).unwrap();
        assert_eq!(out, "[Game]\r\nA=1\r\nC=3\r\n\r\n[Other]\r\nB=2\r\n");
        let out = apply_ini("", &[ch("Game/C", "3")]).unwrap();
        assert_eq!(out, "[Game]\r\nC=3\r\n");
        assert!(apply_ini(INI, &[ch("Game/PoolSizesIncrease", "{bad")]).is_err());
    }
}
