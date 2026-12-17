//! FiveM self-update detection (SYSTEM.md 1.8).
//!
//! Fingerprint = BLAKE3 over (name, content) of the top-level `*.dll` files of `FiveM.app`, plus
//! `components.json` and `citizen\version.txt` (findings §4: those change on update; `CitizenFX.ini`
//! changes on every launch and is excluded). Version = `citizen\version.txt`, falling back to the
//! `Version` attribute of `content_index.xml`.
//!
//! Checked at startup and every time FiveM stops running. A difference from the stored
//! fingerprint publishes `FiveMUpdated`. The very first check only stores it.

use crate::error::Result;
use crate::events::CoreEvent;
use crate::fsutil;
use crate::paths::FiveMPaths;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FiveMFingerprint {
    pub version: Option<String>,
    pub hash: String,
    pub files: u32,
}

/// Reads FiveM's own version string.
pub fn fivem_version(fivem_app: &Path) -> Option<String> {
    if let Ok(v) = fs::read_to_string(fivem_app.join("citizen").join("version.txt")) {
        let v = v.trim();
        if !v.is_empty() {
            return Some(v.to_string());
        }
    }
    let xml = fs::read_to_string(fivem_app.join("content_index.xml")).ok()?;
    let i = xml.find("Version=\"")? + "Version=\"".len();
    let rest = &xml[i..];
    Some(rest[..rest.find('"')?].to_string())
}

/// The files that make up the fingerprint, sorted by name.
pub fn fingerprint_files(fivem_app: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(fivem_app)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.is_file()
                        && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("dll"))
                })
                .collect()
        })
        .unwrap_or_default();
    for extra in [fivem_app.join("components.json"), fivem_app.join("citizen").join("version.txt")] {
        if extra.is_file() {
            files.push(extra);
        }
    }
    files.sort_by_key(|p| p.to_string_lossy().to_ascii_lowercase());
    files
}

pub fn compute_fingerprint(fivem_app: &Path) -> Result<FiveMFingerprint> {
    let files = fingerprint_files(fivem_app);
    let mut h = blake3::Hasher::new();
    for f in &files {
        let rel = f.strip_prefix(fivem_app).unwrap_or(f).to_string_lossy().to_ascii_lowercase();
        let (fh, size) = fsutil::hash_file(f)?;
        h.update(rel.as_bytes());
        h.update(&size.to_le_bytes());
        h.update(fh.as_bytes());
    }
    Ok(FiveMFingerprint { version: fivem_version(fivem_app), hash: h.finalize().to_hex().to_string(), files: files.len() as u32 })
}

/// Persists the last seen fingerprint in `state/fivem_fingerprint.json`.
#[derive(Debug, Clone)]
pub struct UpdateMonitor {
    state_file: PathBuf,
}

impl UpdateMonitor {
    pub fn new(state_dir: &Path) -> Self {
        UpdateMonitor { state_file: state_dir.join("fivem_fingerprint.json") }
    }

    pub fn stored(&self) -> Option<FiveMFingerprint> {
        serde_json::from_slice(&fs::read(&self.state_file).ok()?).ok()
    }

    /// Compares the current install with the stored fingerprint. Returns `FiveMUpdated` when it
    /// changed (and stores the new one). Must only be called while FiveM is **not** running.
    pub fn check(&self, paths: &FiveMPaths) -> Result<Option<CoreEvent>> {
        let now = compute_fingerprint(&paths.fivem_app)?;
        let old = self.stored();
        if old.as_ref() == Some(&now) {
            return Ok(None);
        }
        fsutil::write_json_atomic(&self.state_file, &now)?;
        Ok(match old {
            None => None,
            Some(old) if old.hash == now.hash => None,
            Some(old) => Some(CoreEvent::FiveMUpdated {
                old_version: old.version,
                new_version: now.version.unwrap_or_else(|| format!("unknown-{}", &now.hash[..12])),
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::{fake_install, PathOverrides};

    #[test]
    fn detects_update_but_not_ini_changes() {
        let d = tempfile::tempdir().unwrap();
        let roots = fake_install(d.path());
        let paths = FiveMPaths::from_roots(&roots, &PathOverrides::default()).unwrap();
        let app = &paths.fivem_app;
        fs::write(app.join("adhesive.dll"), b"v1").unwrap();
        fs::write(app.join("components.json"), b"[]").unwrap();
        fs::write(app.join("citizen/version.txt"), b"100\n").unwrap();
        let m = UpdateMonitor::new(&d.path().join("state"));

        assert_eq!(m.check(&paths).unwrap(), None, "first run only stores");
        assert_eq!(m.stored().unwrap().version.as_deref(), Some("100"));

        fs::write(app.join("CitizenFX.ini"), b"[Game]\nchanged=1\n").unwrap();
        fs::write(app.join("cache.log"), b"x").unwrap();
        assert_eq!(m.check(&paths).unwrap(), None, "ini/other files are not part of the fingerprint");

        fs::write(app.join("adhesive.dll"), b"v2").unwrap();
        fs::write(app.join("citizen/version.txt"), b"101").unwrap();
        assert_eq!(
            m.check(&paths).unwrap(),
            Some(CoreEvent::FiveMUpdated { old_version: Some("100".into()), new_version: "101".into() })
        );
        assert_eq!(m.check(&paths).unwrap(), None);
    }

    #[test]
    fn version_falls_back_to_content_index() {
        let d = tempfile::tempdir().unwrap();
        fs::write(
            d.path().join("content_index.xml"),
            "<Caches>\n    <Cache ID=\"fivereborn\" Version=\"1268100116\"><![CDATA[",
        )
        .unwrap();
        assert_eq!(fivem_version(d.path()).as_deref(), Some("1268100116"));
    }
}
