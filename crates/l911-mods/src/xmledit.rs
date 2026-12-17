//! Byte-preserving XML edits for native data files (weapons.meta, timecycle, weather.xml) and for
//! OpenIV `<xml>` operations.
//!
//! The document is parsed into a light tree that remembers the **byte spans** of tags, attribute
//! values and text; every edit splices only those bytes, so comments, spacing, order and line endings
//! stay exactly as they were.
//!
//! Supported XPath subset: `/a/b`, a leading `//` (descendants), `*`, predicates `[n]`,
//! `[@attr='v']`, `[Child='v']` (several allowed), a final `/@attr` or `/text()`.

use crate::error::{ModsError, Result};
use quick_xml::events::Event;
use quick_xml::Reader;

#[derive(Debug, Clone)]
pub struct Attr {
    pub name: String,
    pub value: String,
    /// Span of the value (inside the quotes).
    pub span: (usize, usize),
}

#[derive(Debug, Clone)]
pub struct Node {
    pub name: String,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    /// `<name …>` or `<name …/>`.
    pub start: (usize, usize),
    /// `</name>`; equal to `start` for an empty element.
    pub end: (usize, usize),
    pub empty: bool,
    pub attrs: Vec<Attr>,
}

impl Node {
    /// Bytes between the start and end tag.
    pub fn inner(&self) -> (usize, usize) {
        if self.empty {
            (self.start.1, self.start.1)
        } else {
            (self.start.1, self.end.0)
        }
    }
    pub fn attr(&self, name: &str) -> Option<&Attr> {
        self.attrs.iter().find(|a| a.name == name)
    }
}

pub struct Doc<'a> {
    pub text: &'a str,
    pub nodes: Vec<Node>,
    pub roots: Vec<usize>,
}

fn xml_err(text: &str, pos: usize, e: impl std::fmt::Display) -> ModsError {
    let line = text[..pos.min(text.len())].matches('\n').count() + 1;
    ModsError::Xml(format!("line {line}: {e}"))
}

impl<'a> Doc<'a> {
    pub fn parse(text: &'a str) -> Result<Doc<'a>> {
        let mut r = Reader::from_str(text);
        r.config_mut().trim_text(false);
        let mut nodes: Vec<Node> = Vec::new();
        let mut stack: Vec<usize> = Vec::new();
        let mut roots = Vec::new();
        loop {
            let before = r.buffer_position() as usize;
            let ev = r.read_event().map_err(|e| xml_err(text, before, e))?;
            let after = r.buffer_position() as usize;
            match ev {
                Event::Start(ref b) | Event::Empty(ref b) => {
                    let empty = matches!(ev, Event::Empty(_));
                    let name = b.name().into_inner().to_string();
                    let attrs = scan_attrs(text, before, after);
                    let id = nodes.len();
                    let parent = stack.last().copied();
                    nodes.push(Node { name, parent, children: Vec::new(), start: (before, after), end: (before, after), empty, attrs });
                    match parent {
                        Some(p) => nodes[p].children.push(id),
                        None => roots.push(id),
                    }
                    if !empty {
                        stack.push(id);
                    }
                }
                Event::End(_) => {
                    let id = stack.pop().ok_or_else(|| xml_err(text, before, "unexpected end tag"))?;
                    nodes[id].end = (before, after);
                }
                Event::Eof => break,
                _ => {}
            }
        }
        if let Some(&open) = stack.last() {
            return Err(xml_err(text, nodes[open].start.0, format!("<{}> is not closed", nodes[open].name)));
        }
        Ok(Doc { text, nodes, roots })
    }

    /// Trimmed, unescaped text of an element with no child elements (`None` otherwise).
    pub fn text_of(&self, id: usize) -> Option<String> {
        let n = &self.nodes[id];
        if !n.children.is_empty() {
            return None;
        }
        let (s, e) = n.inner();
        Some(unescape(self.text[s..e].trim()))
    }

    /// Span of the trimmed text of a leaf element (where a new value goes).
    fn text_span(&self, id: usize) -> Option<(usize, usize)> {
        let n = &self.nodes[id];
        if !n.children.is_empty() || n.empty {
            return None;
        }
        let (s, e) = n.inner();
        let raw = &self.text[s..e];
        let lead = raw.len() - raw.trim_start().len();
        let trail = raw.len() - raw.trim_end().len();
        if raw.trim().is_empty() {
            return Some((s, s));
        }
        Some((s + lead, e - trail))
    }

    fn child_text(&self, id: usize, name: &str) -> Option<String> {
        self.nodes[id].children.iter().find(|c| self.nodes[**c].name == name).and_then(|c| self.text_of(*c))
    }

    /// Nodes matching `path` (and the final `@attr` / `text()` selector).
    pub fn select(&self, path: &str) -> Result<(Vec<usize>, Selector)> {
        let xp = XPath::parse(path)?;
        let mut cur: Vec<usize> = Vec::new();
        for (i, step) in xp.steps.iter().enumerate() {
            let candidates: Vec<usize> = if i == 0 {
                if xp.descendant {
                    (0..self.nodes.len()).collect()
                } else {
                    self.roots.clone()
                }
            } else {
                cur.iter().flat_map(|p| self.nodes[*p].children.iter().copied()).collect()
            };
            let named: Vec<usize> = candidates.into_iter().filter(|n| step.name == "*" || self.nodes[*n].name == step.name).collect();
            cur = self.filter(named, &step.preds);
        }
        Ok((cur, xp.selector))
    }

    fn filter(&self, nodes: Vec<usize>, preds: &[Pred]) -> Vec<usize> {
        let mut v = nodes;
        for p in preds {
            v = match p {
                Pred::Index(n) => {
                    // Position among the matched siblings of the same parent.
                    let mut out = Vec::new();
                    let mut seen: std::collections::HashMap<Option<usize>, usize> = Default::default();
                    for id in v {
                        let k = seen.entry(self.nodes[id].parent).or_insert(0);
                        *k += 1;
                        if *k == *n {
                            out.push(id);
                        }
                    }
                    out
                }
                Pred::Attr(a, val) => v.into_iter().filter(|id| self.nodes[*id].attr(a).is_some_and(|x| &x.value == val)).collect(),
                Pred::Child(c, val) => v.into_iter().filter(|id| self.child_text(*id, c).as_deref() == Some(val.as_str())).collect(),
            };
        }
        v
    }

    /// First value at `path` (attribute or text).
    pub fn get(&self, path: &str) -> Result<Option<String>> {
        let (ids, sel) = self.select(path)?;
        let Some(&id) = ids.first() else { return Ok(None) };
        Ok(match sel {
            Selector::Attr(a) => self.nodes[id].attr(&a).map(|x| unescape(&x.value)),
            _ => self.text_of(id),
        })
    }

    /// Every leaf value as `(unique path, value)`: one per attribute of a leaf element, or its text.
    /// Elements are made unique with `[Name='…']`, `[@name='…']` or `[n]`.
    pub fn leaf_values(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for &r in &self.roots {
            self.walk(r, String::new(), &mut out);
        }
        out
    }

    fn step_of(&self, id: usize) -> String {
        let n = &self.nodes[id];
        if let Some(v) = self.child_text(id, "Name").filter(|v| !v.is_empty() && !v.contains('\'')) {
            return format!("{}[Name='{v}']", n.name);
        }
        if let Some(a) = n.attr("name").filter(|a| !a.value.contains('\'')) {
            return format!("{}[@name='{}']", n.name, a.value);
        }
        let siblings: Vec<usize> = match n.parent {
            Some(p) => self.nodes[p].children.iter().copied().filter(|c| self.nodes[*c].name == n.name).collect(),
            None => vec![id],
        };
        if siblings.len() > 1 {
            let pos = siblings.iter().position(|c| *c == id).unwrap_or(0) + 1;
            return format!("{}[{pos}]", n.name);
        }
        n.name.clone()
    }

    fn walk(&self, id: usize, prefix: String, out: &mut Vec<(String, String)>) {
        let path = format!("{prefix}/{}", self.step_of(id));
        let n = &self.nodes[id];
        if n.children.is_empty() {
            if n.attrs.is_empty() {
                if let Some(t) = self.text_of(id) {
                    if !t.is_empty() {
                        out.push((format!("{path}/text()"), t));
                    }
                }
            } else {
                for a in &n.attrs {
                    out.push((format!("{path}/@{}", a.name), unescape(&a.value)));
                }
            }
            return;
        }
        for &c in &n.children {
            self.walk(c, path.clone(), out);
        }
    }
}

/// Sets every match of each `(path, value)`. A path that matches nothing is an error (keys are
/// never invented in game XML).
pub fn set_values(text: &str, changes: &[(String, String)]) -> Result<String> {
    let doc = Doc::parse(text)?;
    let mut edits: Vec<((usize, usize), String)> = Vec::new();
    for (path, value) in changes {
        let (ids, sel) = doc.select(path)?;
        if ids.is_empty() {
            return Err(ModsError::Xml(format!("{path} not found")));
        }
        for id in ids {
            match &sel {
                Selector::Attr(a) => {
                    let at = doc.nodes[id].attr(a).ok_or_else(|| ModsError::Xml(format!("{path}: no attribute {a}")))?;
                    edits.push((at.span, escape(value)));
                }
                _ => {
                    let sp = doc.text_span(id).ok_or_else(|| ModsError::Xml(format!("{path} is not a text element")))?;
                    edits.push((sp, escape(value)));
                }
            }
        }
    }
    Ok(splice(text, edits))
}

/// Applies OpenIV `<xml>` operations (the inner XML of `<xml path="…">`): `add` (`append="First|Last"`),
/// `replace`, `remove`, each with an `xpath`.
pub fn apply_oiv_ops(text: &str, ops_xml: &str) -> Result<String> {
    let wrapped = format!("<ops>{ops_xml}</ops>");
    let ops = Doc::parse(&wrapped)?;
    let root = *ops.roots.first().ok_or_else(|| ModsError::Xml("empty <xml> edit".into()))?;
    let mut cur = text.to_string();
    for &op in &ops.nodes[root].children {
        let n = &ops.nodes[op];
        let xpath = n.attr("xpath").map(|a| unescape(&a.value)).ok_or_else(|| ModsError::Xml(format!("<{}> without xpath", n.name)))?;
        let (s, e) = n.inner();
        let content = wrapped[s..e].trim().to_string();
        let doc = Doc::parse(&cur)?;
        let (ids, _) = doc.select(&xpath)?;
        if ids.is_empty() {
            return Err(ModsError::Xml(format!("{} {xpath}: no match", n.name)));
        }
        let mut edits = Vec::new();
        for id in ids {
            let node = &doc.nodes[id];
            match n.name.as_str() {
                "add" => {
                    let first = n.attr("append").is_some_and(|a| a.value.eq_ignore_ascii_case("first"));
                    if node.empty {
                        // <x/> → <x>content</x>
                        let tag = &cur[node.start.0..node.start.1];
                        let open = format!("{}>", tag.trim_end_matches("/>").trim_end());
                        edits.push((node.start, format!("{open}{content}</{}>", node.name)));
                    } else if first {
                        edits.push(((node.start.1, node.start.1), content.clone()));
                    } else {
                        edits.push(((node.end.0, node.end.0), content.clone()));
                    }
                }
                "replace" => edits.push(((node.start.0, node.end.1), content.clone())),
                "remove" => edits.push(((node.start.0, node.end.1), String::new())),
                other => return Err(ModsError::Xml(format!("unsupported OIV xml operation <{other}>"))),
            }
        }
        cur = splice(&cur, edits);
    }
    // The result must still be XML.
    Doc::parse(&cur)?;
    Ok(cur)
}

fn splice(text: &str, mut edits: Vec<((usize, usize), String)>) -> String {
    edits.sort_by(|a, b| b.0 .0.cmp(&a.0 .0).then(b.0 .1.cmp(&a.0 .1)));
    let mut out = text.to_string();
    let mut last_start = usize::MAX;
    for ((s, e), v) in edits {
        if e > last_start {
            continue; // overlapping edit of the same span (duplicate match): first one wins
        }
        out.replace_range(s..e, &v);
        last_start = s;
    }
    out
}

fn scan_attrs(text: &str, start: usize, end: usize) -> Vec<Attr> {
    let tag = &text[start..end];
    let b = tag.as_bytes();
    let mut i = 1;
    while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' && b[i] != b'/' {
        i += 1;
    }
    let mut out = Vec::new();
    loop {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() || b[i] == b'>' || b[i] == b'/' || b[i] == b'?' {
            break;
        }
        let ns = i;
        while i < b.len() && b[i] != b'=' && !b[i].is_ascii_whitespace() && b[i] != b'>' {
            i += 1;
        }
        let name = tag[ns..i].to_string();
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b'=') {
            i += 1;
        }
        if i >= b.len() || (b[i] != b'"' && b[i] != b'\'') {
            break;
        }
        let q = b[i];
        i += 1;
        let vs = i;
        while i < b.len() && b[i] != q {
            i += 1;
        }
        out.push(Attr { name, value: tag[vs..i].to_string(), span: (start + vs, start + i) });
        i += 1;
    }
    out
}

pub fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

// ------------------------------------------------------------------ XPath subset

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selector {
    Element,
    Attr(String),
    Text,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Pred {
    Index(usize),
    Attr(String, String),
    Child(String, String),
}

#[derive(Debug, Clone)]
struct Step {
    name: String,
    preds: Vec<Pred>,
}

struct XPath {
    descendant: bool,
    steps: Vec<Step>,
    selector: Selector,
}

impl XPath {
    fn parse(p: &str) -> Result<XPath> {
        let bad = |why: &str| ModsError::Xml(format!("unsupported xpath {p:?}: {why}"));
        let p = p.trim();
        let (descendant, body) = if let Some(r) = p.strip_prefix("//") {
            (true, r)
        } else if let Some(r) = p.strip_prefix('/') {
            (false, r)
        } else {
            (true, p)
        };
        // Split on '/' outside brackets and quotes.
        let mut parts = Vec::new();
        let (mut depth, mut quote, mut cur) = (0i32, None::<char>, String::new());
        for ch in body.chars() {
            match (ch, quote) {
                ('\'' | '"', None) => {
                    quote = Some(ch);
                    cur.push(ch)
                }
                (c, Some(q)) if c == q => {
                    quote = None;
                    cur.push(ch)
                }
                ('[', None) => {
                    depth += 1;
                    cur.push(ch)
                }
                (']', None) => {
                    depth -= 1;
                    cur.push(ch)
                }
                ('/', None) if depth == 0 => parts.push(std::mem::take(&mut cur)),
                _ => cur.push(ch),
            }
        }
        parts.push(cur);
        if parts.iter().any(|s| s.is_empty()) {
            return Err(bad("empty step (only a leading // is supported)"));
        }
        let mut selector = Selector::Element;
        if let Some(last) = parts.last() {
            if let Some(a) = last.strip_prefix('@') {
                selector = Selector::Attr(a.to_string());
                parts.pop();
            } else if last == "text()" {
                selector = Selector::Text;
                parts.pop();
            }
        }
        if parts.is_empty() {
            return Err(bad("no element step"));
        }
        let mut steps = Vec::new();
        for s in parts {
            let (name, rest) = match s.find('[') {
                Some(i) => (s[..i].to_string(), &s[i..]),
                None => (s.clone(), ""),
            };
            if name.is_empty() || name.contains(['(', ':', '@']) {
                return Err(bad(&format!("step {s}")));
            }
            let mut preds = Vec::new();
            let mut r = rest;
            while let Some(stripped) = r.strip_prefix('[') {
                let close = find_close(stripped).ok_or_else(|| bad("unclosed ["))?;
                let inner = stripped[..close].trim();
                r = &stripped[close + 1..];
                if let Ok(n) = inner.parse::<usize>() {
                    preds.push(Pred::Index(n.max(1)));
                    continue;
                }
                let (lhs, rhs) = inner.split_once('=').ok_or_else(|| bad(&format!("predicate [{inner}]")))?;
                let rhs = rhs.trim();
                let val = rhs
                    .strip_prefix('\'')
                    .and_then(|v| v.strip_suffix('\''))
                    .or_else(|| rhs.strip_prefix('"').and_then(|v| v.strip_suffix('"')))
                    .ok_or_else(|| bad(&format!("predicate value {rhs}")))?;
                let lhs = lhs.trim();
                match lhs.strip_prefix('@') {
                    Some(a) => preds.push(Pred::Attr(a.to_string(), val.to_string())),
                    None => preds.push(Pred::Child(lhs.trim_end_matches("/text()").to_string(), val.to_string())),
                }
            }
            if !r.trim().is_empty() {
                return Err(bad(&format!("after predicates: {r}")));
            }
            steps.push(Step { name, preds });
        }
        Ok(XPath { descendant, steps, selector })
    }
}

fn find_close(s: &str) -> Option<usize> {
    let mut quote = None;
    for (i, c) in s.char_indices() {
        match (c, quote) {
            ('\'' | '"', None) => quote = Some(c),
            (c, Some(q)) if c == q => quote = None,
            (']', None) => return Some(i),
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: &str = "<?xml version=\"1.0\"?>\r\n<CWeaponInfoBlob>\r\n  <Infos>\r\n    <Item>\r\n      <Infos>\r\n        <Item type=\"CWeaponInfo\">\r\n          <Name>WEAPON_PISTOL</Name>\r\n          <Damage value=\"26.000000\" />\r\n          <!-- keep me -->\r\n        </Item>\r\n        <Item type=\"CWeaponInfo\">\r\n          <Name>WEAPON_SMG</Name>\r\n          <Damage value=\"22.000000\" />\r\n        </Item>\r\n      </Infos>\r\n    </Item>\r\n  </Infos>\r\n</CWeaponInfoBlob>\r\n";

    #[test]
    fn get_and_set_keep_every_other_byte() {
        let d = Doc::parse(W).unwrap();
        let p = "/CWeaponInfoBlob/Infos/Item/Infos/Item[Name='WEAPON_SMG']/Damage/@value";
        assert_eq!(d.get(p).unwrap().as_deref(), Some("22.000000"));
        let out = set_values(W, &[(p.to_string(), "30.000000".into())]).unwrap();
        assert_eq!(out, W.replace("22.000000", "30.000000"));
        assert!(out.contains("<!-- keep me -->"));
    }

    #[test]
    fn leaf_values_are_addressable() {
        let d = Doc::parse(W).unwrap();
        let leaves = d.leaf_values();
        assert!(leaves.iter().any(|(k, v)| k == "/CWeaponInfoBlob/Infos/Item/Infos/Item[Name='WEAPON_PISTOL']/Damage/@value" && v == "26.000000"));
        for (k, v) in &leaves {
            assert_eq!(d.get(k).unwrap().as_deref(), Some(v.as_str()), "{k}");
        }
    }

    #[test]
    fn text_rows_and_timecycle_shape() {
        let t = "<timecycle_keyframe_data>\n <cycle name=\"CLEAR\">\n  <region name=\"GLOBAL\">\n   <light_dir_mult> 0.09 0.0 5.0</light_dir_mult>\n  </region>\n </cycle>\n</timecycle_keyframe_data>\n";
        let p = "/timecycle_keyframe_data/cycle[@name='CLEAR']/region[@name='GLOBAL']/light_dir_mult/text()";
        assert_eq!(Doc::parse(t).unwrap().get(p).unwrap().as_deref(), Some("0.09 0.0 5.0"));
        let out = set_values(t, &[(p.into(), "1 2 3".into())]).unwrap();
        assert!(out.contains("<light_dir_mult> 1 2 3</light_dir_mult>"));
    }

    #[test]
    fn oiv_operations() {
        let ops = r#"<add xpath="/CWeaponInfoBlob/Infos/Item/Infos" append="Last"><Item type="CWeaponInfo"><Name>WEAPON_NEW</Name></Item></add>
                     <replace xpath="//Item[Name='WEAPON_PISTOL']/Damage"><Damage value="99.0" /></replace>
                     <remove xpath="//Item[Name='WEAPON_SMG']" />"#;
        let out = apply_oiv_ops(W, ops).unwrap();
        let d = Doc::parse(&out).unwrap();
        assert_eq!(d.get("//Item[Name='WEAPON_PISTOL']/Damage/@value").unwrap().as_deref(), Some("99.0"));
        assert!(d.get("//Item[Name='WEAPON_SMG']/Damage/@value").unwrap().is_none());
        assert!(d.select("//Item[Name='WEAPON_NEW']").unwrap().0.len() == 1);
        assert!(apply_oiv_ops(W, r#"<remove xpath="//Nope" />"#).is_err());
        assert!(apply_oiv_ops(W, r#"<remove xpath="//a[contains(x)]" />"#).is_err());
    }

    #[test]
    fn broken_xml_reports_line() {
        let e = Doc::parse("<a>\n<b>\n</a>").err().unwrap().to_string();
        assert!(e.contains("line"), "{e}");
    }
}
