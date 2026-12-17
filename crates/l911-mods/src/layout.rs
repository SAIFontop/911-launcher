//! Where things are, and how a target is named.
//!
//! Target ids (stored in `mod_files.target`, lowercase, `/`-separated):
//! - `file:app/<path under FiveM.app>` or `file:cfx/<path under %APPDATA%\CitizenFX>` — a whole file;
//! - `rpf:<archive under FiveM.app>|<entry>` — an entry of a `mods\` archive (`rpf:mods/update/update.rpf|common/data/x.meta`);
//! - `val:<app|cfx>/<file>|<key>` — one value of a native data file (`val:app/citizen/common/data/visualsettings.dat|car.siren.x`).

use crate::error::{ModsError, Result};
use crate::model::TargetKind;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Layout {
    /// `...\FiveM\FiveM.app`
    pub app: PathBuf,
    /// `%APPDATA%\CitizenFX`
    pub cfx: PathBuf,
    /// GTA V folder (read-only, always).
    pub gta: Option<PathBuf>,
    /// The section's own data: `<app data>\mods\` (store, bases, staging, cache).
    pub data: PathBuf,
}

impl Layout {
    pub fn from_paths(p: &l911_core::FiveMPaths, data: PathBuf) -> Layout {
        Layout { app: p.fivem_app.clone(), cfx: p.citizenfx_dir.clone(), gta: p.gta_path.clone().filter(|_| p.gta_path_valid), data }
    }
    pub fn mods_dir(&self) -> PathBuf {
        self.app.join("mods")
    }
    pub fn store(&self) -> PathBuf {
        self.data.join("store")
    }
    pub fn bases(&self) -> PathBuf {
        self.data.join("bases")
    }
    pub fn staging(&self) -> PathBuf {
        self.data.join("staging")
    }
    pub fn cache(&self) -> PathBuf {
        self.data.join("cache")
    }
    pub fn work(&self) -> PathBuf {
        self.data.join("work")
    }
    pub fn shots(&self) -> PathBuf {
        self.data.join("screenshots")
    }

    /// `app/<rel>` / `cfx/<rel>` → absolute path.
    pub fn scoped(&self, scoped: &str) -> Result<PathBuf> {
        let (root, rel) = match scoped.split_once('/') {
            Some(("app", r)) => (&self.app, r),
            Some(("cfx", r)) => (&self.cfx, r),
            _ => return Err(ModsError::Invalid(format!("bad target scope {scoped:?}"))),
        };
        join_rel(root, rel)
    }

    /// The file a target lives in on disk (what a backup must capture).
    pub fn physical(&self, target: &str) -> Result<PathBuf> {
        let t = Target::parse(target)?;
        match t.kind {
            TargetKind::File => self.scoped(&t.file),
            TargetKind::RpfEntry => join_rel(&self.app, &t.file),
            TargetKind::XmlValue => self.scoped(&t.file),
        }
    }

    /// The game's copy of a `mods\` archive: `mods/update/update.rpf` → `<GTA>\update\update.rpf`.
    pub fn game_archive(&self, archive_rel: &str) -> Option<PathBuf> {
        let rest = archive_rel.strip_prefix("mods/")?;
        let p = join_rel(self.gta.as_ref()?, rest).ok()?;
        p.is_file().then_some(p)
    }

    pub fn display(&self, target: &str) -> String {
        match Target::parse(target) {
            Ok(t) => {
                let file = t.file.replacen("app/", "FiveM.app/", 1).replacen("cfx/", "CitizenFX/", 1).replace('/', "\\");
                match t.kind {
                    TargetKind::File => file,
                    TargetKind::RpfEntry => format!("FiveM.app\\{} › {}", t.file.replace('/', "\\"), t.key),
                    TargetKind::XmlValue => format!("{file} › {}", t.key),
                }
            }
            Err(_) => target.to_string(),
        }
    }
}

/// A parsed target id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub kind: TargetKind,
    /// `file:`/`val:` → scoped file (`app/...`); `rpf:` → archive rel under FiveM.app.
    pub file: String,
    /// `rpf:` → entry; `val:` → key; `file:` → empty.
    pub key: String,
}

impl Target {
    pub fn file(scoped: &str) -> String {
        format!("file:{}", norm(scoped))
    }
    pub fn rpf(archive: &str, entry: &str) -> String {
        format!("rpf:{}|{}", norm(archive), norm(entry))
    }
    /// Keys keep their case (XPath predicates compare text), files are lowercased.
    pub fn val(scoped_file: &str, key: &str) -> String {
        format!("val:{}|{}", norm(scoped_file), key)
    }

    pub fn parse(s: &str) -> Result<Target> {
        let bad = || ModsError::Invalid(format!("bad target {s:?}"));
        let (kind, rest) = s.split_once(':').ok_or_else(bad)?;
        Ok(match kind {
            "file" => Target { kind: TargetKind::File, file: rest.to_string(), key: String::new() },
            "rpf" => {
                let (a, e) = rest.split_once('|').ok_or_else(bad)?;
                Target { kind: TargetKind::RpfEntry, file: a.to_string(), key: e.to_string() }
            }
            "val" => {
                let (f, k) = rest.split_once('|').ok_or_else(bad)?;
                Target { kind: TargetKind::XmlValue, file: f.to_string(), key: k.to_string() }
            }
            _ => return Err(bad()),
        })
    }
}

/// Lowercase, `/`, no leading `/`, no `.`/`..` segments.
pub fn norm(p: &str) -> String {
    p.replace('\\', "/").split('/').filter(|s| !s.is_empty() && *s != ".").collect::<Vec<_>>().join("/").to_ascii_lowercase()
}

/// `root` + `rel` (a `/` path), refusing anything that would leave `root`.
pub fn join_rel(root: &Path, rel: &str) -> Result<PathBuf> {
    let mut out = root.to_path_buf();
    for seg in rel.replace('\\', "/").split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." || seg.contains(':') {
            return Err(ModsError::Rejected(format!("path escapes its folder: {rel}")));
        }
        out.push(seg);
    }
    Ok(out)
}

/// Case-insensitive "is `p` inside `base`" on normalised components.
pub fn is_under(p: &Path, base: &Path) -> bool {
    let a: Vec<String> = comps(p);
    let b: Vec<String> = comps(base);
    a.len() >= b.len() && a[..b.len()] == b[..]
}

fn comps(p: &Path) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                v.pop();
            }
            Component::CurDir => {}
            other => v.push(other.as_os_str().to_string_lossy().to_ascii_lowercase()),
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_round_trip() {
        let t = Target::rpf("mods\\Update\\update.rpf", "common/data/X.meta");
        assert_eq!(t, "rpf:mods/update/update.rpf|common/data/x.meta");
        let p = Target::parse(&t).unwrap();
        assert_eq!(p.kind, TargetKind::RpfEntry);
        assert_eq!(p.key, "common/data/x.meta");
        let v = Target::val("app/citizen/common/data/visualsettings.dat", "car.Siren");
        assert_eq!(Target::parse(&v).unwrap().key, "car.Siren");
    }

    #[test]
    fn join_rel_refuses_escape() {
        let r = Path::new("C:\\x");
        assert!(join_rel(r, "a/../../b").is_err());
        assert!(join_rel(r, "c:/windows").is_err());
        assert_eq!(join_rel(r, "a/./b").unwrap(), Path::new("C:\\x\\a\\b"));
        assert!(is_under(Path::new("C:\\X\\a\\B"), Path::new("c:\\x")));
        assert!(!is_under(Path::new("C:\\xy\\a"), Path::new("c:\\x")));
    }
}
