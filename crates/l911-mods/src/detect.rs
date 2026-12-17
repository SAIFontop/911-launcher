//! Steps 2 (detection, SYSTEM.md 2.3.2) and 4 (plan) — and OIV conversion (2.3 "تحويل OIV").
//!
//! Every detector looks at the staged files; the highest confidence names the mod's kind, and each
//! file is planned by the detector that claimed it. Nothing here writes to the game: generated
//! payloads (OIV `<xml>` results, archives built for `createIfNotExist`) go to `<staging>\_gen\`.

use crate::archive::Archives;
use crate::engine::{same_value, Engine};
use crate::error::{ModsError, Result};
use crate::layout::{join_rel, norm, Layout, Target};
use crate::model::*;
use crate::rules::PureRules;
use crate::staging::{ext_of, IGNORED_EXT, NESTED_ARCHIVE_EXT, PLUGIN_EXT};
use crate::xmledit::Doc;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

pub const ASSET_EXT: &[&str] = &["ydr", "ytd", "yft", "ydd", "ymt", "meta", "awc", "ybn", "ymap", "ytyp", "ycd", "ypt", "rel", "ymf", "gfx"];
const GEN: &str = "_gen";

/// One planned change (internal form of [`PlanOp`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pending {
    /// `put` | `delete` | `set`
    pub op: String,
    pub target: String,
    pub kind: TargetKind,
    /// Payload file, relative to the staging folder.
    pub source: Option<String>,
    pub hash: Option<String>,
    pub value: Option<String>,
    pub category: Category,
    pub change: ChangeKind,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Analysis {
    pub name: Option<String>,
    pub version: Option<String>,
    pub author: Option<String>,
    pub detections: Vec<Detection>,
    pub pending: Vec<Pending>,
    pub needs_target: Vec<String>,
    pub warnings: Vec<Warning>,
    pub needs_consent: bool,
    pub preview: Option<String>,
}

/// `name → [(archive under the GTA folder, entry)]`, built from `rpf.list` of the game archives.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AssetIndex {
    pub key: String,
    pub by_name: HashMap<String, Vec<(String, String)>>,
}

impl AssetIndex {
    /// Archives listed: `update\update.rpf` first (patched files win), then `x64*.rpf`, `common.rpf`.
    pub async fn build(gta: &Path, archives: &dyn Archives, cache: &Path) -> Result<AssetIndex> {
        let mut list: Vec<String> = vec!["update/update.rpf".into()];
        if let Ok(rd) = std::fs::read_dir(gta) {
            let mut names: Vec<String> = rd
                .filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().to_ascii_lowercase())
                .filter(|n| n.ends_with(".rpf") && (n.starts_with("x64") || n == "common.rpf"))
                .collect();
            names.sort();
            list.extend(names);
        }
        let mut key = String::new();
        for a in &list {
            if let Ok(m) = std::fs::metadata(join_rel(gta, a)?) {
                key.push_str(&format!("{a}:{}:{};", m.len(), m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0)));
            }
        }
        let file = cache.join("asset_index.json");
        if let Ok(b) = std::fs::read(&file) {
            if let Ok(ix) = serde_json::from_slice::<AssetIndex>(&b) {
                if ix.key == key {
                    return Ok(ix);
                }
            }
        }
        let mut by_name: HashMap<String, Vec<(String, String)>> = HashMap::new();
        for a in &list {
            let p = join_rel(gta, a)?;
            if !p.is_file() {
                continue;
            }
            match archives.list(&p).await {
                Ok(entries) => {
                    for e in entries {
                        let name = e.rsplit('/').next().unwrap_or(&e).to_string();
                        by_name.entry(name).or_default().push((a.clone(), e));
                    }
                }
                Err(e) => tracing::warn!(%e, archive = a, "asset index: archive skipped"),
            }
        }
        let ix = AssetIndex { key, by_name };
        let _ = std::fs::create_dir_all(cache);
        let _ = l911_core::fsutil::write_json_atomic(&file, &ix);
        Ok(ix)
    }

    /// Best `(archive, entry)` for a package file: entries ending with the package path win, then
    /// a single hit, then the `update.rpf` hit.
    pub fn find(&self, pkg_path: &str) -> Option<(String, String)> {
        let p = norm(pkg_path);
        let name = p.rsplit('/').next()?.to_string();
        let hits = self.by_name.get(&name)?;
        let suffix: Vec<&(String, String)> = hits.iter().filter(|(_, e)| p.len() > name.len() && (e.ends_with(&p) || p.ends_with(e.as_str()))).collect();
        if suffix.len() == 1 {
            return Some(suffix[0].clone());
        }
        if hits.len() == 1 {
            return Some(hits[0].clone());
        }
        let upd: Vec<&(String, String)> = hits.iter().filter(|(a, _)| a == "update/update.rpf").collect();
        if upd.len() == 1 {
            return Some(upd[0].clone());
        }
        None
    }

    pub fn contains(&self, archive: &str, entry: &str) -> bool {
        let name = entry.rsplit('/').next().unwrap_or(entry);
        self.by_name.get(name).is_some_and(|v| v.iter().any(|(a, e)| a == archive && e == entry))
    }
}

pub struct Ctx<'a> {
    pub layout: &'a Layout,
    pub archives: &'a dyn Archives,
    pub rules: &'a PureRules,
    pub engine: &'a Engine<'a>,
    pub index: Option<&'a AssetIndex>,
}

/// `mods/<game path>` for an `.rpf` in a package, when its place in the game can be told from its path.
pub fn rpf_game_rel(pkg_path: &str) -> Option<String> {
    let segs: Vec<String> = norm(pkg_path).split('/').map(str::to_string).collect();
    let top = |s: &str| s == "common.rpf" || (s.starts_with("x64") && s.ends_with(".rpf") && s.len() == 8);
    for i in 0..segs.len() {
        let s = segs[i].as_str();
        if s == "mods" && i + 1 < segs.len() {
            return Some(segs[i + 1..].join("/"));
        }
        if s == "update" || s == "x64" || top(s) {
            return Some(segs[i..].join("/"));
        }
    }
    if segs.len() == 1 && segs[0] == "update.rpf" {
        return Some("update/update.rpf".into());
    }
    None
}

fn hash_rel(stage: &Path, rel: &str) -> Result<String> {
    Ok(l911_core::fsutil::hash_file(&join_rel(stage, rel)?)?.0)
}

fn read_text(p: &Path) -> Result<String> {
    let b = std::fs::read(p).map_err(ModsError::io(p))?;
    String::from_utf8(b).map_err(|_| ModsError::Invalid(format!("{} is not UTF-8 text", p.display())))
}

/// Validates a target given by a package manifest or by the user.
pub fn check_target(t: &str) -> Result<Target> {
    let p = Target::parse(t)?;
    join_rel(Path::new("C:\\x"), &p.file)?;
    let ok = match p.kind {
        TargetKind::File => ["app/mods/", "app/plugins/", "app/citizen/"].iter().any(|r| p.file.starts_with(r)) && !p.file.contains("/../"),
        TargetKind::RpfEntry => p.file.starts_with("mods/") && p.file.ends_with(".rpf") && !p.key.is_empty() && !p.key.split('/').any(|s| s == ".."),
        TargetKind::XmlValue => p.file.starts_with("app/citizen/") || p.file == "cfx/gta5_settings.xml",
    };
    if !ok {
        return Err(ModsError::Rejected(format!("target outside the folders mods may change: {t}")));
    }
    Ok(p)
}

impl Ctx<'_> {
    fn pending_put(&self, stage: &Path, target: String, kind: TargetKind, source: &str) -> Result<Pending> {
        let hash = hash_rel(stage, source)?;
        let t = Target::parse(&target)?;
        let (category, change) = match kind {
            TargetKind::File => {
                let exists = self.layout.physical(&target).map(|p| p.exists()).unwrap_or(false);
                (self.rules.classify(&t.file), if exists { ChangeKind::Replace } else { ChangeKind::New })
            }
            TargetKind::RpfEntry => {
                let game = t.file.strip_prefix("mods/").unwrap_or(&t.file);
                let known = self.index.is_some_and(|ix| ix.contains(game, &t.key));
                (self.rules.classify(&t.key), if known { ChangeKind::Replace } else { ChangeKind::New })
            }
            TargetKind::XmlValue => (self.rules.classify(&t.file), ChangeKind::Merge),
        };
        Ok(Pending { op: "put".into(), target, kind, source: Some(source.to_string()), hash: Some(hash), value: None, category, change })
    }

    fn pending_delete(&self, target: String) -> Result<Pending> {
        let t = Target::parse(&target)?;
        Ok(Pending { op: "delete".into(), target, kind: TargetKind::RpfEntry, source: None, hash: None, value: None, category: self.rules.classify(&t.key), change: ChangeKind::Delete })
    }

    fn pending_set(&self, file: &str, key: &str, value: String) -> Pending {
        Pending {
            op: "set".into(),
            target: Target::val(file, key),
            kind: TargetKind::XmlValue,
            source: None,
            hash: None,
            value: Some(value),
            category: self.rules.classify(file),
            change: ChangeKind::Merge,
        }
    }

    /// Steps 2 + 4.
    pub async fn analyze(&self, stage: &Path, files: &[StagedFile], overrides: &[TargetChoice]) -> Result<Analysis> {
        let mut a = Analysis::default();
        let mut claimed: BTreeMap<String, ModKind> = BTreeMap::new();
        let lower: HashMap<String, &StagedFile> = files.iter().map(|f| (f.path.to_ascii_lowercase(), f)).collect();

        // Pkg911
        let manifest = files.iter().find(|f| f.path.eq_ignore_ascii_case("manifest.json") || f.path.to_ascii_lowercase().ends_with("/manifest.json") && f.path.matches('/').count() == 1);
        if let Some(m) = manifest {
            if let Ok(pkg) = serde_json::from_str::<Pkg911>(&read_text(&join_rel(stage, &m.path)?)?) {
                if pkg.format == "911mod" {
                    let root = m.path.rsplit_once('/').map(|(d, _)| format!("{d}/")).unwrap_or_default();
                    claimed.insert(m.path.clone(), ModKind::Pkg911);
                    a.name = Some(pkg.name.clone());
                    a.version = pkg.version.clone();
                    a.author = pkg.author.clone();
                    for f in &pkg.files {
                        let src = format!("{root}{}", f.src.replace('\\', "/"));
                        let sf = lower.get(&src.to_ascii_lowercase()).ok_or_else(|| ModsError::Invalid(format!("manifest file missing: {src}")))?;
                        let t = check_target(&f.target)?;
                        if t.kind == TargetKind::XmlValue {
                            return Err(ModsError::Invalid(format!("{}: values go in `values`", f.target)));
                        }
                        let target = if t.kind == TargetKind::File { Target::file(&t.file) } else { Target::rpf(&t.file, &t.key) };
                        a.pending.push(self.pending_put(stage, target, t.kind, &sf.path)?);
                        claimed.insert(sf.path.clone(), ModKind::Pkg911);
                    }
                    for v in &pkg.values {
                        let target = Target::val(&norm(&v.file), &v.key);
                        check_target(&target)?;
                        a.pending.push(self.pending_set(&norm(&v.file), &v.key, v.value.clone()));
                    }
                    a.detections.push(Detection { kind: ModKind::Pkg911, confidence: 1.0, files: claimed.keys().cloned().collect() });
                }
            }
        }

        // OIV
        if let Some(asm) = files.iter().find(|f| f.path.eq_ignore_ascii_case("assembly.xml")) {
            let mut mine = vec![asm.path.clone()];
            self.oiv(stage, &read_text(&join_rel(stage, &asm.path)?)?, &lower, &mut a, &mut mine).await?;
            for f in &mine {
                claimed.insert(f.clone(), ModKind::Oiv);
            }
            a.detections.push(Detection { kind: ModKind::Oiv, confidence: 0.95, files: mine });
        }

        // Per-file detectors for what is left.
        let mut by_kind: BTreeMap<&'static str, (ModKind, f32, Vec<String>)> = BTreeMap::new();
        let ov: HashMap<String, &str> = overrides.iter().map(|o| (o.file.to_ascii_lowercase(), o.target.as_str())).collect();
        for f in files {
            if claimed.contains_key(&f.path) || f.path.starts_with(GEN) {
                continue;
            }
            let ext = ext_of(&f.path);
            let name = f.path.rsplit('/').next().unwrap_or(&f.path).to_ascii_lowercase();
            if IGNORED_EXT.contains(&ext.as_str()) || NESTED_ARCHIVE_EXT.contains(&ext.as_str()) {
                continue;
            }
            if let Some(t) = ov.get(&f.path.to_ascii_lowercase()) {
                let t = check_target(t)?;
                let target = if t.kind == TargetKind::File { Target::file(&t.file) } else { Target::rpf(&t.file, &t.key) };
                a.pending.push(self.pending_put(stage, target, t.kind, &f.path)?);
                by_kind.entry("loose").or_insert((ModKind::LooseAsset, 0.7, vec![])).2.push(f.path.clone());
                continue;
            }
            if PLUGIN_EXT.contains(&ext.as_str()) {
                a.needs_consent = true;
                a.warnings.push(Warning::new("plugin", Severity::Danger, Some(&f.path), None));
                a.pending.push(self.pending_put(stage, Target::file(&format!("app/plugins/{name}")), TargetKind::File, &f.path)?);
                by_kind.entry("plugin").or_insert((ModKind::Plugin, 0.5, vec![])).2.push(f.path.clone());
            } else if ext == "rpf" {
                match rpf_game_rel(&f.path) {
                    Some(rel) => {
                        if self.layout.gta.is_some() && self.layout.game_archive(&format!("mods/{rel}")).is_none() {
                            a.warnings.push(Warning::new("rpf_not_in_game", Severity::Warn, Some(&f.path), Some(rel.clone())));
                        }
                        a.pending.push(self.pending_put(stage, Target::file(&format!("app/mods/{rel}")), TargetKind::File, &f.path)?);
                    }
                    None => a.needs_target.push(f.path.clone()),
                }
                by_kind.entry("rpf").or_insert((ModKind::Rpf, 0.9, vec![])).2.push(f.path.clone());
            } else if name == "gta5_settings.xml" {
                self.settings(stage, &f.path, &mut a).await?;
                by_kind.entry("settings").or_insert((ModKind::Settings, 0.8, vec![])).2.push(f.path.clone());
            } else if let Some(scoped) = visual_target(&name) {
                self.visual(stage, &f.path, &scoped, &mut a).await?;
                by_kind.entry("visual").or_insert((ModKind::VisualData, 0.85, vec![])).2.push(f.path.clone());
            } else if ASSET_EXT.contains(&ext.as_str()) {
                match self.index.and_then(|ix| ix.find(&f.path)) {
                    Some((arc, entry)) => a.pending.push(self.pending_put(stage, Target::rpf(&format!("mods/{arc}"), &entry), TargetKind::RpfEntry, &f.path)?),
                    None => a.needs_target.push(f.path.clone()),
                }
                by_kind.entry("loose").or_insert((ModKind::LooseAsset, 0.7, vec![])).2.push(f.path.clone());
            } else {
                a.warnings.push(Warning::new("unrecognised", Severity::Info, Some(&f.path), None));
            }
        }
        for (_, (kind, conf, files)) in by_kind {
            a.detections.push(Detection { kind, confidence: conf, files });
        }
        a.detections.sort_by(|x, y| y.confidence.total_cmp(&x.confidence));
        if a.needs_target.iter().any(|_| self.index.is_none()) {
            a.warnings.push(Warning::new("no_asset_index", Severity::Info, None, None));
        }
        a.preview = preview(stage, files);
        // A whole-archive replacement and entry edits of the same archive cannot both be managed.
        let whole: Vec<String> = a.pending.iter().filter(|p| p.kind == TargetKind::File && p.target.ends_with(".rpf")).map(|p| p.target.trim_start_matches("file:app/").to_string()).collect();
        if a.pending.iter().any(|p| p.kind == TargetKind::RpfEntry && whole.iter().any(|w| p.target.starts_with(&format!("rpf:{w}|")))) {
            a.warnings.push(Warning::new("whole_archive_conflict", Severity::Danger, None, None));
        }
        Ok(a)
    }

    async fn settings(&self, stage: &Path, rel: &str, a: &mut Analysis) -> Result<()> {
        let file = "cfx/gta5_settings.xml";
        let pkg = read_text(&join_rel(stage, rel)?)?;
        // Diff against the base (before any mod), not the current file other mods already changed.
        let cur = match self.engine.value_text(file).await {
            Ok((t, b)) => match b.and_then(|b| b.hash) {
                Some(h) => self.engine.base_text(&h)?,
                None => t,
            },
            Err(e) => {
                a.warnings.push(Warning::new("settings_missing", Severity::Warn, Some(rel), Some(e.to_string())));
                return Ok(());
            }
        };
        let schemas = l911_files::schema::Schemas::embedded();
        let base: HashMap<String, String> = l911_files::visual::parse_xml_settings(&cur)?.into_iter().map(|e| (e.key.to_ascii_lowercase(), e.value)).collect();
        for e in l911_files::visual::parse_xml_settings(&pkg)? {
            let Some(def) = schemas.setting(&e.key) else { continue };
            if def.readonly {
                continue;
            }
            if base.get(&e.key.to_ascii_lowercase()).is_some_and(|b| !same_value(b, &e.value)) {
                a.pending.push(self.pending_set(file, &def.path, e.value.clone()));
            }
        }
        Ok(())
    }

    /// Native graphics data: value-by-value diff against the base, so two graphics mods merge.
    async fn visual(&self, stage: &Path, rel: &str, scoped: &str, a: &mut Analysis) -> Result<()> {
        let pkg = read_text(&join_rel(stage, rel)?)?;
        let base = match self.engine.value_text(scoped).await {
            Ok((t, b)) => match b.and_then(|b| b.hash) {
                Some(h) => self.engine.base_text(&h)?,
                None => t,
            },
            Err(e) => {
                a.warnings.push(Warning::new("no_value_merge", Severity::Warn, Some(rel), Some(e.to_string())));
                a.pending.push(self.pending_put(stage, Target::file(scoped), TargetKind::File, rel)?);
                return Ok(());
            }
        };
        let mut skipped = 0u32;
        if scoped.ends_with("visualsettings.dat") {
            let base_vals: HashMap<String, String> = l911_files::visual::parse_vs(&base).into_iter().map(|e| (e.key.to_ascii_lowercase(), e.value)).collect();
            let mut seen = std::collections::HashSet::new();
            for e in l911_files::visual::parse_vs(&pkg) {
                if !seen.insert(e.key.to_ascii_lowercase()) {
                    continue;
                }
                match base_vals.get(&e.key.to_ascii_lowercase()) {
                    Some(b) if !same_value(b, &e.value) => a.pending.push(self.pending_set(scoped, &e.key, e.value.clone())),
                    Some(_) => {}
                    None => skipped += 1,
                }
            }
        } else {
            let bd = Doc::parse(&base)?;
            let base_vals: HashMap<String, String> = bd.leaf_values().into_iter().collect();
            for (k, v) in Doc::parse(&pkg)?.leaf_values() {
                match base_vals.get(&k) {
                    Some(b) if !same_value(b, &v) => a.pending.push(self.pending_set(scoped, &k, v)),
                    Some(_) => {}
                    None => skipped += 1,
                }
            }
        }
        if skipped > 0 {
            a.warnings.push(Warning::new("unknown_keys_skipped", Severity::Info, Some(rel), Some(skipped.to_string())));
        }
        Ok(())
    }

    // ---------------------------------------------------------------- OIV

    async fn oiv(&self, stage: &Path, assembly: &str, lower: &HashMap<String, &StagedFile>, a: &mut Analysis, mine: &mut Vec<String>) -> Result<()> {
        let doc = Doc::parse(assembly)?;
        let get = |p: &str| doc.get(p).ok().flatten().filter(|s| !s.is_empty());
        a.name = a.name.take().or_else(|| get("/package/metadata/name"));
        a.author = a.author.take().or_else(|| get("/package/metadata/author/displayName"));
        a.version = a.version.take().or_else(|| {
            let (ma, mi) = (get("/package/metadata/version/major")?, get("/package/metadata/version/minor").unwrap_or_else(|| "0".into()));
            Some(match get("/package/metadata/version/tag") {
                Some(t) => format!("{ma}.{mi} {t}"),
                None => format!("{ma}.{mi}"),
            })
        });
        let (content, _) = doc.select("/package/content")?;
        let Some(&content) = content.first() else { return Err(ModsError::Invalid("assembly.xml has no <content>".into())) };
        let gen = stage.join(GEN);
        std::fs::create_dir_all(&gen).map_err(ModsError::io(&gen))?;
        for &c in &doc.nodes[content].children.clone() {
            let n = &doc.nodes[c];
            match n.name.as_str() {
                "archive" => {
                    let path = n.attr("path").map(|x| x.value.clone()).unwrap_or_default();
                    let create = n.attr("createIfNotExist").is_some_and(|x| x.value.eq_ignore_ascii_case("true"));
                    self.oiv_archive(stage, &doc, c, &norm(&path), create, lower, a, mine).await?;
                }
                "add" => {
                    // Loose file into the GTA folder: FiveM only loads plugins from plugins\.
                    let target = doc.text_of(c).unwrap_or_default();
                    let src = self.oiv_source(&doc, c, lower).ok_or_else(|| ModsError::Invalid(format!("OIV source missing for {target}")))?;
                    mine.push(src.clone());
                    let ext = ext_of(&target);
                    if PLUGIN_EXT.contains(&ext.as_str()) {
                        a.needs_consent = true;
                        a.warnings.push(Warning::new("plugin", Severity::Danger, Some(&src), None));
                        let name = norm(&target).rsplit('/').next().unwrap_or_default().to_string();
                        a.pending.push(self.pending_put(stage, Target::file(&format!("app/plugins/{name}")), TargetKind::File, &src)?);
                    } else {
                        a.warnings.push(Warning::new("loose_unsupported", Severity::Warn, Some(&target), None));
                    }
                }
                "delete" | "text" | "defaultText" => {
                    a.warnings.push(Warning::new("oiv_op_unsupported", Severity::Warn, doc.text_of(c).as_deref(), Some(n.name.clone())));
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn oiv_source(&self, doc: &Doc<'_>, node: usize, lower: &HashMap<String, &StagedFile>) -> Option<String> {
        let src = norm(&doc.nodes[node].attr("source")?.value);
        lower.get(&format!("content/{src}")).or_else(|| lower.get(&src)).map(|f| f.path.clone())
    }

    #[allow(clippy::too_many_arguments)]
    async fn oiv_archive(&self, stage: &Path, doc: &Doc<'_>, node: usize, path: &str, create: bool, lower: &HashMap<String, &StagedFile>, a: &mut Analysis, mine: &mut Vec<String>) -> Result<()> {
        let archive = format!("mods/{path}");
        let in_game = self.layout.game_archive(&archive).is_some() || join_rel(&self.layout.app, &archive)?.is_file();
        if !in_game && !create && self.layout.gta.is_some() {
            return Err(ModsError::NotFound(format!("{path} is not in the GTA folder")));
        }
        // createIfNotExist on an archive the game does not have → build it whole, install as a file.
        let build_new = !in_game && create;
        let mut new_files: Vec<(String, PathBuf)> = Vec::new();
        let mut staged_entries: HashMap<String, PathBuf> = HashMap::new();
        let mut stack: Vec<(usize, String)> = vec![(node, String::new())];
        while let Some((n, prefix)) = stack.pop() {
            for &c in &doc.nodes[n].children {
                let el = &doc.nodes[c];
                match el.name.as_str() {
                    "archive" => {
                        let sub = norm(&el.attr("path").map(|x| x.value.clone()).unwrap_or_default());
                        stack.push((c, format!("{prefix}{sub}/")));
                    }
                    "add" => {
                        let entry = format!("{prefix}{}", norm(&doc.text_of(c).unwrap_or_default()));
                        let src = self.oiv_source(doc, c, lower).ok_or_else(|| ModsError::Invalid(format!("OIV source missing for {entry}")))?;
                        mine.push(src.clone());
                        staged_entries.insert(entry.clone(), join_rel(stage, &src)?);
                        if build_new {
                            new_files.push((entry, join_rel(stage, &src)?));
                        } else {
                            a.pending.push(self.pending_put(stage, Target::rpf(&archive, &entry), TargetKind::RpfEntry, &src)?);
                        }
                    }
                    "delete" => {
                        let entry = format!("{prefix}{}", norm(&doc.text_of(c).unwrap_or_default()));
                        if !build_new {
                            a.pending.push(self.pending_delete(Target::rpf(&archive, &entry))?);
                        }
                    }
                    "xml" => {
                        let entry = format!("{prefix}{}", norm(&el.attr("path").map(|x| x.value.clone()).unwrap_or_default()));
                        let (s, e) = el.inner();
                        let ops = &doc.text[s..e];
                        // Base: a file this package adds, else the game's (or existing mods\) copy.
                        let gen = stage.join(GEN).join(format!("{}.xml", uuid::Uuid::new_v4().simple()));
                        let base_text = match staged_entries.get(&entry) {
                            Some(p) => read_text(p)?,
                            None => {
                                let src = match self.layout.game_archive(&archive) {
                                    Some(g) => g,
                                    None => join_rel(&self.layout.app, &archive)?,
                                };
                                if !self.archives.extract(&src, &entry, &gen).await? {
                                    return Err(ModsError::NotFound(format!("{entry} is not in {path}")));
                                }
                                read_text(&gen)?
                            }
                        };
                        let out = crate::xmledit::apply_oiv_ops(&base_text, ops)?;
                        std::fs::write(&gen, out.as_bytes()).map_err(ModsError::io(&gen))?;
                        let rel = format!("{GEN}/{}", gen.file_name().unwrap_or_default().to_string_lossy());
                        staged_entries.insert(entry.clone(), gen.clone());
                        if build_new {
                            new_files.retain(|(e, _)| e != &entry);
                            new_files.push((entry, gen));
                        } else {
                            a.pending.retain(|p| p.target != Target::rpf(&archive, &entry));
                            a.pending.push(self.pending_put(stage, Target::rpf(&archive, &entry), TargetKind::RpfEntry, &rel)?);
                        }
                    }
                    _ => {}
                }
            }
        }
        if build_new {
            let out = stage.join(GEN).join(format!("{}.rpf", uuid::Uuid::new_v4().simple()));
            self.archives.create(&out, &new_files).await?;
            let rel = format!("{GEN}/{}", out.file_name().unwrap_or_default().to_string_lossy());
            a.pending.push(self.pending_put(stage, Target::file(&format!("app/{archive}")), TargetKind::File, &rel)?);
            if path.contains("dlcpacks/") {
                a.warnings.push(Warning::new("addon_dlc_needs_dlclist", Severity::Warn, Some(path), None));
            }
        }
        Ok(())
    }
}

/// `citizen\common\data\…` place of a native graphics data file.
pub fn visual_target(name: &str) -> Option<String> {
    let n = name.to_ascii_lowercase();
    if n == "visualsettings.dat" {
        return Some("app/citizen/common/data/visualsettings.dat".into());
    }
    if n.ends_with(".xml") && (n.starts_with("w_") || n.starts_with("timecycle")) {
        return Some(format!("app/citizen/common/data/timecycle/{n}"));
    }
    if n == "weather.xml" {
        return Some("app/citizen/common/data/levels/gta5/weather.xml".into());
    }
    None
}

fn preview(stage: &Path, files: &[StagedFile]) -> Option<String> {
    use base64::Engine as _;
    let imgs: Vec<&StagedFile> = files.iter().filter(|f| matches!(ext_of(&f.path).as_str(), "png" | "jpg" | "jpeg" | "webp") && f.size <= 600 * 1024).collect();
    let pick = imgs
        .iter()
        .find(|f| ["preview", "cover", "screenshot", "thumb", "banner"].iter().any(|k| f.path.to_ascii_lowercase().contains(k)))
        .or_else(|| imgs.first())?;
    let bytes = std::fs::read(join_rel(stage, &pick.path).ok()?).ok()?;
    let mime = match ext_of(&pick.path).as_str() {
        "png" => "image/png",
        "webp" => "image/webp",
        _ => "image/jpeg",
    };
    Some(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

/// `manifest.json` of the 911 package format.
#[derive(Debug, Clone, Deserialize)]
pub struct Pkg911 {
    pub format: String,
    pub name: String,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub files: Vec<PkgFile>,
    #[serde(default)]
    pub values: Vec<PkgValue>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PkgFile {
    pub src: String,
    pub target: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PkgValue {
    pub file: String,
    pub key: String,
    pub value: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rpf_paths_map_to_mods() {
        assert_eq!(rpf_game_rel("MyMod/update/update.rpf").as_deref(), Some("update/update.rpf"));
        assert_eq!(rpf_game_rel("update.rpf").as_deref(), Some("update/update.rpf"));
        assert_eq!(rpf_game_rel("pack/x64e.rpf").as_deref(), Some("x64e.rpf"));
        assert_eq!(rpf_game_rel("a/mods/x64/dlcpacks/p/dlc.rpf").as_deref(), Some("x64/dlcpacks/p/dlc.rpf"));
        assert_eq!(rpf_game_rel("random.rpf"), None);
    }

    #[test]
    fn targets_are_confined() {
        assert!(check_target("file:app/plugins/x.asi").is_ok());
        assert!(check_target("file:app/fivem.exe").is_err());
        assert!(check_target("file:app/mods/../x.dll").is_err());
        assert!(check_target("rpf:mods/update/update.rpf|common/data/x.meta").is_ok());
        assert!(check_target("rpf:citizen/x.rpf|a").is_err());
        assert!(check_target("val:cfx/gta5_settings.xml|graphics/LodScale").is_ok());
        assert!(check_target("val:cfx/other.xml|x").is_err());
    }

    #[test]
    fn index_prefers_path_then_update() {
        let mut ix = AssetIndex::default();
        ix.by_name.insert("w_pi_pistol.ydr".into(), vec![("x64e.rpf".into(), "models/cdimages/weapons.rpf/w_pi_pistol.ydr".into()), ("update/update.rpf".into(), "x64/models/cdimages/weapons.rpf/w_pi_pistol.ydr".into())]);
        assert_eq!(ix.find("w_pi_pistol.ydr").unwrap().0, "update/update.rpf");
        assert_eq!(ix.find("models/cdimages/weapons.rpf/w_pi_pistol.ydr").unwrap().0, "update/update.rpf");
    }
}
