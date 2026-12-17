//! Validation before save (SYSTEM.md 2.2 "المحرر"): XML/META with line + column, INI/CFG (duplicates,
//! unknown keys), visualsettings.dat (numbers are numbers), JSON. Schema checks for the two
//! schema-backed files are added as warnings by [`crate::schema`].

use crate::schema::Schemas;
use crate::text::FileKind;
use quick_xml::events::Event;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Warning,
    Info,
}

/// One problem. `line`/`column` are 1-based; `column` counts characters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Issue {
    pub line: u32,
    pub column: u32,
    pub end_column: Option<u32>,
    pub severity: Severity,
    /// Stable code for translation, e.g. `xml.mismatched_end`.
    pub code: String,
    /// English technical detail (shown under the translated message).
    pub message: String,
}

impl Issue {
    fn new(line: u32, column: u32, severity: Severity, code: &str, message: impl Into<String>) -> Issue {
        Issue { line, column, end_column: None, severity, code: code.into(), message: message.into() }
    }
    fn span(mut self, end_column: u32) -> Issue {
        self.end_column = Some(end_column);
        self
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ValidationReport {
    pub kind: FileKind,
    pub errors: u32,
    pub warnings: u32,
    pub issues: Vec<Issue>,
}

impl ValidationReport {
    pub fn from_issues(kind: FileKind, mut issues: Vec<Issue>) -> Self {
        issues.sort_by_key(|i| (i.line, i.column));
        ValidationReport {
            kind,
            errors: issues.iter().filter(|i| i.severity == Severity::Error).count() as u32,
            warnings: issues.iter().filter(|i| i.severity == Severity::Warning).count() as u32,
            issues,
        }
    }
}

/// Validates `text` as the file `file_name` would be read.
pub fn validate(file_name: &str, kind: FileKind, text: &str, schemas: &Schemas) -> ValidationReport {
    let lower = file_name.to_lowercase();
    let mut issues = match kind {
        FileKind::Xml | FileKind::Meta => validate_xml(text),
        FileKind::Ini => {
            let known = if lower == "citizenfx.ini" { Some(CITIZENFX_INI_KEYS) } else { None };
            validate_ini(text, known)
        }
        FileKind::Cfg => validate_cfg(text),
        FileKind::VisualSettings => validate_visualsettings(text),
        FileKind::Json => validate_json(text),
        _ => Vec::new(),
    };
    let has_errors = issues.iter().any(|i| i.severity == Severity::Error);
    if !has_errors {
        if lower == "gta5_settings.xml" {
            issues.extend(schemas.check_gta5_settings(text));
        } else if kind == FileKind::VisualSettings {
            issues.extend(schemas.check_visualsettings(text));
        }
    }
    ValidationReport::from_issues(kind, issues)
}

/// 1-based (line, column-in-chars) of a byte offset.
pub fn line_col(text: &str, offset: usize) -> (u32, u32) {
    let offset = offset.min(text.len());
    let offset = (0..=offset).rev().find(|&o| text.is_char_boundary(o)).unwrap_or(0);
    let before = &text[..offset];
    let line = before.matches('\n').count() as u32 + 1;
    let line_start = before.rfind('\n').map(|i| i + 1).unwrap_or(0);
    let col = text[line_start..offset].trim_end_matches('\r').chars().count() as u32 + 1;
    (line, col)
}

// ---------------------------------------------------------------- XML / META

pub fn validate_xml(text: &str) -> Vec<Issue> {
    let mut issues = Vec::new();
    let mut reader = quick_xml::Reader::from_str(text);
    {
        let cfg = reader.config_mut();
        cfg.check_end_names = true;
        cfg.check_comments = true;
        cfg.trim_text(false);
    }
    // (name, byte offset of '<')
    let mut stack: Vec<(String, usize)> = Vec::new();
    let mut roots = 0u32;
    loop {
        let start = reader.buffer_position() as usize;
        match reader.read_event() {
            Ok(Event::Eof) => break,
            Ok(Event::Start(e)) => {
                if stack.is_empty() {
                    roots += 1;
                    if roots == 2 {
                        let (l, c) = line_col(text, start);
                        issues.push(Issue::new(l, c, Severity::Error, "xml.multiple_roots", "a second root element"));
                    }
                }
                check_attrs(text, start, e.attributes(), &mut issues);
                stack.push((e.name().as_ref().to_string(), start));
            }
            Ok(Event::Empty(e)) => {
                if stack.is_empty() {
                    roots += 1;
                    if roots == 2 {
                        let (l, c) = line_col(text, start);
                        issues.push(Issue::new(l, c, Severity::Error, "xml.multiple_roots", "a second root element"));
                    }
                }
                check_attrs(text, start, e.attributes(), &mut issues);
            }
            Ok(Event::End(_)) => {
                stack.pop();
            }
            Ok(Event::Text(t)) => {
                let t: &str = t.as_ref();
                if stack.is_empty() && t.bytes().any(|b| !b.is_ascii_whitespace()) {
                    let off = start + t.bytes().position(|b| !b.is_ascii_whitespace()).unwrap_or(0);
                    let (l, c) = line_col(text, off);
                    issues.push(Issue::new(l, c, Severity::Error, "xml.text_outside_root", "text outside the root element"));
                }
            }
            Ok(Event::GeneralRef(r)) => {
                let name = AsRef::<str>::as_ref(&r).to_string();
                let known = matches!(name.as_str(), "lt" | "gt" | "amp" | "apos" | "quot") || name.starts_with('#');
                if !known {
                    let (l, c) = line_col(text, start);
                    issues.push(Issue::new(l, c, Severity::Error, "xml.unknown_entity", format!("&{name}; is not defined")));
                } else if let Some(num) = name.strip_prefix('#') {
                    let ok = match num.strip_prefix('x').or_else(|| num.strip_prefix('X')) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok(),
                        None => num.parse().ok(),
                    }
                    .and_then(char::from_u32)
                    .is_some();
                    if !ok {
                        let (l, c) = line_col(text, start);
                        issues.push(Issue::new(l, c, Severity::Error, "xml.bad_char_ref", format!("&{name}; is not a valid character")));
                    }
                }
            }
            Ok(_) => {}
            Err(e) => {
                let pos = reader.error_position() as usize;
                let (l, c) = line_col(text, pos);
                let code = match &e {
                    quick_xml::Error::IllFormed(quick_xml::errors::IllFormedError::MismatchedEndTag { .. }) => "xml.mismatched_end",
                    quick_xml::Error::IllFormed(quick_xml::errors::IllFormedError::UnmatchedEndTag(_)) => "xml.unmatched_end",
                    quick_xml::Error::IllFormed(quick_xml::errors::IllFormedError::MissingEndTag(_)) => "xml.unclosed",
                    _ => "xml.syntax",
                };
                if code == "xml.unclosed" {
                    if let Some((name, at)) = stack.last() {
                        let (l, c) = line_col(text, *at);
                        issues.push(Issue::new(l, c, Severity::Error, code, format!("<{name}> is never closed")));
                        return issues;
                    }
                }
                issues.push(Issue::new(l, c, Severity::Error, code, e.to_string()));
                return issues;
            }
        }
    }
    if let Some((name, at)) = stack.last() {
        let (l, c) = line_col(text, *at);
        issues.push(Issue::new(l, c, Severity::Error, "xml.unclosed", format!("<{name}> is never closed")));
    }
    if roots == 0 && issues.is_empty() {
        issues.push(Issue::new(1, 1, Severity::Error, "xml.no_root", "no root element"));
    }
    issues
}

fn check_attrs(text: &str, tag_start: usize, mut attrs: quick_xml::events::attributes::Attributes<'_>, issues: &mut Vec<Issue>) {
    use quick_xml::events::attributes::AttrError;
    for a in attrs.with_checks(true) {
        if let Err(e) = a {
            let rel = match &e {
                AttrError::ExpectedEq(p) | AttrError::ExpectedValue(p) | AttrError::UnquotedValue(p) => *p,
                AttrError::ExpectedQuote(p, _) | AttrError::Duplicated(p, _) => *p,
            };
            let (l, c) = line_col(text, tag_start + 1 + rel);
            issues.push(Issue::new(l, c, Severity::Error, "xml.bad_attribute", e.to_string()));
            return;
        }
    }
}

// ---------------------------------------------------------------- INI

/// `CitizenFX.ini` keys seen on the user's machine plus documented ones (findings/files.md).
pub const CITIZENFX_INI_KEYS: &[(&str, &str)] = &[
    ("game", "ivpath"),
    ("game", "pathcl2"),
    ("game", "poolsizesincrease"),
    ("game", "defaultbuild"),
    ("game", "savedbuildnumber"),
    ("game", "updatechannel"),
    ("game", "purelevel"),
    ("game", "disableosversioncheck"),
    ("game", "enablefullmemorydump"),
    ("game", "disablecrashreporting"),
    ("game", "beta"),
];

pub fn validate_ini(text: &str, known: Option<&[(&str, &str)]>) -> Vec<Issue> {
    let mut issues = Vec::new();
    let mut section = String::new();
    let mut seen: HashMap<(String, String), u32> = HashMap::new();
    for (i, raw) in text.split('\n').enumerate() {
        let ln = i as u32 + 1;
        let line = raw.trim_end_matches('\r');
        let t = line.trim();
        let indent = (line.len() - line.trim_start().len()) as u32;
        if t.is_empty() || t.starts_with(';') || t.starts_with('#') {
            continue;
        }
        if t.starts_with('[') {
            if !t.ends_with(']') || t.len() < 3 {
                issues.push(Issue::new(ln, indent + 1, Severity::Error, "ini.bad_section", format!("bad section header {t}")));
            } else {
                section = t[1..t.len() - 1].trim().to_lowercase();
            }
            continue;
        }
        let Some(eq) = t.find('=') else {
            issues.push(Issue::new(ln, indent + 1, Severity::Error, "ini.bad_line", "expected key=value").span(indent + 1 + t.chars().count() as u32));
            continue;
        };
        let key = t[..eq].trim();
        if key.is_empty() {
            issues.push(Issue::new(ln, indent + 1, Severity::Error, "ini.empty_key", "key is empty"));
            continue;
        }
        let k = (section.clone(), key.to_lowercase());
        if let Some(first) = seen.get(&k) {
            issues.push(
                Issue::new(ln, indent + 1, Severity::Warning, "ini.duplicate_key", format!("{key} already set on line {first}; the last one wins"))
                    .span(indent + 1 + key.chars().count() as u32),
            );
        } else {
            seen.insert(k.clone(), ln);
        }
        if let Some(known) = known {
            if !known.iter().any(|(s, kk)| *s == k.0 && *kk == k.1) {
                issues.push(
                    Issue::new(ln, indent + 1, Severity::Warning, "ini.unknown_key", format!("{key} is not a known key in [{section}]"))
                        .span(indent + 1 + key.chars().count() as u32),
                );
            }
            if k.1 == "poolsizesincrease" {
                let v = t[eq + 1..].trim();
                if let Err(e) = serde_json::from_str::<serde_json::Value>(v) {
                    let col = line.find('=').map(|p| p as u32 + 2).unwrap_or(1);
                    issues.push(Issue::new(ln, col, Severity::Error, "ini.bad_json", format!("PoolSizesIncrease is not valid JSON: {e}")));
                }
            }
        }
    }
    issues
}

// ---------------------------------------------------------------- CFG (fivem.cfg)

/// A token with its char column (1-based).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tok {
    pub text: String,
    pub col: u32,
    /// Byte range in the line, including quotes.
    pub start: usize,
    pub end: usize,
    pub quoted: bool,
}

/// Splits a cfg line into tokens (double quotes group, `//` and `#` start a comment outside quotes).
/// `Err(col)` = unterminated quote starting at `col`.
pub fn cfg_tokens(line: &str) -> Result<Vec<Tok>, u32> {
    let mut toks = Vec::new();
    let b = line.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if c == b'#' || (c == b'/' && b.get(i + 1) == Some(&b'/')) {
            break;
        }
        let col = line[..i].chars().count() as u32 + 1;
        if c == b'"' {
            match line[i + 1..].find('"') {
                Some(rel) => {
                    let end = i + 1 + rel + 1;
                    toks.push(Tok { text: line[i + 1..end - 1].to_string(), col, start: i, end, quoted: true });
                    i = end;
                }
                None => return Err(col),
            }
        } else {
            let end = line[i..].find(|ch: char| ch.is_ascii_whitespace()).map(|r| i + r).unwrap_or(b.len());
            toks.push(Tok { text: line[i..end].to_string(), col, start: i, end, quoted: false });
            i = end;
        }
    }
    Ok(toks)
}

const CFG_COMMANDS: &[(&str, usize)] = &[
    ("unbindall", 0),
    ("bind", 3),
    ("rbind", 4),
    ("unbind", 2),
    ("runbind", 3),
    ("seta", 2),
    ("set", 2),
    ("sets", 2),
    ("setr", 2),
    ("exec", 1),
    ("echo", 0),
    ("toggle", 1),
    ("vstr", 1),
    ("wait", 0),
];

pub fn validate_cfg(text: &str) -> Vec<Issue> {
    let mut issues = Vec::new();
    let mut convars: HashMap<String, u32> = HashMap::new();
    for (i, raw) in text.split('\n').enumerate() {
        let ln = i as u32 + 1;
        let line = raw.trim_end_matches('\r');
        let toks = match cfg_tokens(line) {
            Ok(t) => t,
            Err(col) => {
                issues.push(Issue::new(ln, col, Severity::Error, "cfg.unbalanced_quote", "a quote is never closed"));
                continue;
            }
        };
        let Some(cmd) = toks.first() else { continue };
        let name = cmd.text.to_lowercase();
        match CFG_COMMANDS.iter().find(|(c, _)| *c == name) {
            None => issues.push(
                Issue::new(ln, cmd.col, Severity::Info, "cfg.unknown_command", format!("{} is not a command FiveM writes here", cmd.text))
                    .span(cmd.col + cmd.text.chars().count() as u32),
            ),
            Some((_, need)) => {
                if toks.len() - 1 < *need {
                    issues.push(Issue::new(
                        ln,
                        cmd.col,
                        Severity::Error,
                        "cfg.missing_args",
                        format!("{} needs {} argument(s), found {}", cmd.text, need, toks.len() - 1),
                    ));
                    continue;
                }
                if matches!(name.as_str(), "seta" | "set" | "sets" | "setr") {
                    let key = toks[1].text.to_lowercase();
                    if let Some(first) = convars.get(&key) {
                        issues.push(
                            Issue::new(ln, toks[1].col, Severity::Warning, "cfg.duplicate_convar", format!("{} already set on line {first}; the last one wins", toks[1].text))
                                .span(toks[1].col + toks[1].end as u32 - toks[1].start as u32),
                        );
                    } else {
                        convars.insert(key, ln);
                    }
                }
            }
        }
    }
    issues
}

// ---------------------------------------------------------------- visualsettings.dat

/// One parsed data line of visualsettings.dat (byte ranges inside the line).
#[derive(Debug, Clone, PartialEq)]
pub struct VsLine {
    pub key: String,
    pub key_col: u32,
    /// (text, byte start, byte end) of each value token.
    pub values: Vec<(String, usize, usize)>,
}

/// Splits a visualsettings line: `key value [value…]`, `#` or `//` comments, blank lines → `None`.
pub fn vs_parse_line(line: &str) -> Option<VsLine> {
    let code_end = [line.find('#'), line.find("//")].into_iter().flatten().min().unwrap_or(line.len());
    let code = &line[..code_end];
    let mut toks = Vec::new();
    let mut i = 0;
    let b = code.as_bytes();
    while i < b.len() {
        if b[i].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let end = code[i..].find(|c: char| c.is_ascii_whitespace()).map(|r| i + r).unwrap_or(b.len());
        toks.push((code[i..end].to_string(), i, end));
        i = end;
    }
    let mut it = toks.into_iter();
    let (key, ks, _) = it.next()?;
    Some(VsLine { key, key_col: line[..ks].chars().count() as u32 + 1, values: it.collect() })
}

pub fn parse_number(s: &str) -> Option<f64> {
    let t = s.strip_suffix('f').unwrap_or(s);
    t.parse::<f64>().ok().filter(|v| v.is_finite())
}

pub fn validate_visualsettings(text: &str) -> Vec<Issue> {
    let mut issues = Vec::new();
    let mut seen: HashMap<String, u32> = HashMap::new();
    for (i, raw) in text.split('\n').enumerate() {
        let ln = i as u32 + 1;
        let line = raw.trim_end_matches('\r');
        let Some(p) = vs_parse_line(line) else { continue };
        if p.values.is_empty() {
            // The game's own file has such a line (`.0`, line 247 of update.rpf's copy) and ignores it.
            issues.push(
                Issue::new(ln, p.key_col, Severity::Warning, "vs.missing_value", format!("{} has no value; the game ignores this line", p.key))
                    .span(p.key_col + p.key.chars().count() as u32),
            );
            continue;
        }
        for (v, s, e) in &p.values {
            if parse_number(v).is_none() {
                let col = line[..*s].chars().count() as u32 + 1;
                issues.push(
                    Issue::new(ln, col, Severity::Error, "vs.not_number", format!("{v} is not a number"))
                        .span(col + line[*s..*e].chars().count() as u32),
                );
            }
        }
        let k = p.key.to_lowercase();
        if let Some(first) = seen.get(&k) {
            issues.push(
                Issue::new(ln, p.key_col, Severity::Warning, "vs.duplicate_key", format!("{} already set on line {first}", p.key))
                    .span(p.key_col + p.key.chars().count() as u32),
            );
        } else {
            seen.insert(k, ln);
        }
    }
    issues
}

// ---------------------------------------------------------------- JSON

pub fn validate_json(text: &str) -> Vec<Issue> {
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(_) => Vec::new(),
        Err(e) => vec![Issue::new(e.line() as u32, e.column().max(1) as u32, Severity::Error, "json.syntax", e.to_string())],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first_error(issues: &[Issue]) -> &Issue {
        issues.iter().find(|i| i.severity == Severity::Error).expect("an error")
    }

    #[test]
    fn xml_valid_real_shape() {
        let t = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n\r\n<Settings>\r\n  <version value=\"27\" />\r\n  <graphics>\r\n    <LodScale value=\"0.800000\" />\r\n  </graphics>\r\n</Settings>\r\n";
        assert!(validate_xml(t).is_empty(), "{:?}", validate_xml(t));
    }

    #[test]
    fn xml_broken_reports_correct_line() {
        // line 5 closes the wrong element
        let t = "<?xml version=\"1.0\"?>\r\n<Settings>\r\n  <graphics>\r\n    <LodScale value=\"1\" />\r\n  </graphix>\r\n</Settings>\r\n";
        let i = validate_xml(t);
        let e = first_error(&i);
        assert_eq!(e.code, "xml.mismatched_end");
        assert_eq!(e.line, 5, "{e:?}");
        assert_eq!(e.column, 3, "{e:?}");
    }

    #[test]
    fn xml_unclosed_points_at_opening_tag() {
        let t = "<a>\n  <b>\n    <c/>\n</a>";
        let e = validate_xml(t);
        let e = first_error(&e);
        assert!(e.code == "xml.mismatched_end" || e.code == "xml.unclosed", "{e:?}");
        assert_eq!(e.line, 4);
        let t = "<a>\n  <b>\n";
        let e = validate_xml(t);
        let e = first_error(&e);
        assert_eq!(e.code, "xml.unclosed");
        assert_eq!((e.line, e.column), (2, 3), "{e:?}");
    }

    #[test]
    fn xml_attribute_and_entity_errors() {
        let e = validate_xml("<a>\n<b value=1 />\n</a>");
        assert_eq!(first_error(&e).code, "xml.bad_attribute");
        assert_eq!(first_error(&e).line, 2);
        let e = validate_xml("<a>&nope;</a>");
        assert_eq!(first_error(&e).code, "xml.unknown_entity");
        assert!(validate_xml("<a>&amp;&#65;&#x42;</a>").is_empty());
        let e = validate_xml("<a/><b/>");
        assert_eq!(first_error(&e).code, "xml.multiple_roots");
        let e = validate_xml("   ");
        assert_eq!(first_error(&e).code, "xml.no_root");
    }

    #[test]
    fn ini_rules() {
        let t = "[Game]\r\nIVPath=C:\\GTA\r\nUpdateChannel=beta\r\nupdatechannel=canary\r\nFoo=1\r\nnonsense\r\nPoolSizesIncrease={bad\r\n";
        let i = validate_ini(t, Some(CITIZENFX_INI_KEYS));
        let codes: Vec<(&str, u32)> = i.iter().map(|x| (x.code.as_str(), x.line)).collect();
        assert!(codes.contains(&("ini.duplicate_key", 4)), "{codes:?}");
        assert!(codes.contains(&("ini.unknown_key", 5)));
        assert!(codes.contains(&("ini.bad_line", 6)));
        assert!(codes.contains(&("ini.bad_json", 7)));
    }

    #[test]
    fn cfg_rules() {
        let t = "// generated by CitizenFX\r\nunbindall\r\nrbind vrp KEYBOARD BACK \"CANCELNUI\"\r\nrbind vrp KEYBOARD BACK \"OTHER\"\r\nseta \"cl_drawFPS\" \"false\"\r\nseta \"cl_drawfps\" \"true\"\r\nseta \"x\r\nfoo bar\r\nseta \"only\"\r\n";
        let i = validate_cfg(t);
        let codes: Vec<(&str, u32)> = i.iter().map(|x| (x.code.as_str(), x.line)).collect();
        assert!(!codes.iter().any(|(c, l)| *l == 4 && *c != "cfg.unknown_command"), "rbind duplicates are legal: {codes:?}");
        assert!(codes.contains(&("cfg.duplicate_convar", 6)), "{codes:?}");
        assert!(codes.contains(&("cfg.unbalanced_quote", 7)));
        assert!(codes.contains(&("cfg.unknown_command", 8)));
        assert!(codes.contains(&("cfg.missing_args", 9)));
    }

    #[test]
    fn visualsettings_rules() {
        let t = "# comment\r\ncar.headlight.day.emissive.on\t\t20.0\r\nfoo 1.0 2.0 3.0 # inline\r\nbar abc\r\nbaz\r\nfoo 2\r\n";
        let i = validate_visualsettings(t);
        let codes: Vec<(&str, u32, u32)> = i.iter().map(|x| (x.code.as_str(), x.line, x.column)).collect();
        assert!(codes.contains(&("vs.not_number", 4, 5)), "{codes:?}");
        assert!(codes.contains(&("vs.missing_value", 5, 1)));
        assert!(codes.contains(&("vs.duplicate_key", 6, 1)));
        assert_eq!(codes.len(), 3);
    }

    #[test]
    fn json_line_col() {
        let i = validate_json("{\n  \"a\": 1,\n  \"b\": }\n");
        assert_eq!(i[0].line, 3);
    }

    #[test]
    fn line_col_counts_chars() {
        assert_eq!(line_col("ab\r\ncd", 4), (2, 1));
        assert_eq!(line_col("ab\r\ncd", 5), (2, 2));
        assert_eq!(line_col("é\nx", 3), (2, 1));
    }
}
