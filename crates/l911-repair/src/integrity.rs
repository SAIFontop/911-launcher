//! FiveM's own file manifest `FiveM.app\content_index.xml` (findings §4): the reference for
//! `fivem.integrity` and for restoring `citizen\` in a full reset.
//!
//! ```xml
//! <Caches><Cache ID="fivereborn" Version="1268100116"><![CDATA[<CacheInfo>
//!   <ContentFile Name="citizen/…" Size="150112" SHA1Hash="…" SHA256Hash="…" CompressedSize="…"></ContentFile>
//! …</CacheInfo>]]></Cache></Caches>
//! ```

use quick_xml::events::Event;
use quick_xml::Reader;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestFile {
    /// Relative to `FiveM.app`, `\` separated.
    pub rel: String,
    pub size: u64,
    /// Lowercase hex.
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Manifest {
    pub version: Option<String>,
    pub files: Vec<ManifestFile>,
}

pub fn parse_manifest(xml: &str) -> Result<Manifest, String> {
    let mut out = Manifest::default();
    let mut reader = Reader::from_str(xml);
    let mut inner = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) if e.name().as_ref() == "Cache" => {
                for a in e.attributes().flatten() {
                    if a.key.as_ref() == "Version" {
                        out.version = Some(a.value.to_string());
                    }
                }
            }
            Ok(Event::CData(c)) => inner.push_str(&c.into_inner()),
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("content_index.xml: {e}")),
            _ => {}
        }
    }
    // Older layouts may put the entries directly in the document.
    let body = if inner.is_empty() { xml } else { inner.as_str() };
    let mut r = Reader::from_str(body);
    loop {
        match r.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) if e.name().as_ref() == "ContentFile" => {
                let (mut name, mut size, mut sha) = (None, None, None);
                for a in e.attributes().flatten() {
                    let v = a.value.to_string();
                    match a.key.as_ref() {
                        "Name" => name = Some(v),
                        "Size" => size = v.parse::<u64>().ok(),
                        "SHA256Hash" => sha = Some(v.to_ascii_lowercase()),
                        _ => {}
                    }
                }
                if let (Some(n), Some(s), Some(h)) = (name, size, sha) {
                    if is_safe_rel(&n) {
                        out.files.push(ManifestFile { rel: n.replace('/', "\\"), size: s, sha256: h });
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("content_index.xml entries: {e}")),
            _ => {}
        }
    }
    if out.files.is_empty() {
        return Err("content_index.xml has no ContentFile entries".into());
    }
    Ok(out)
}

/// A manifest name must stay inside FiveM.app (no `..`, no drive, no root).
fn is_safe_rel(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(['/', '\\'])
        && !name.contains(':')
        && name.split(['/', '\\']).all(|p| !p.is_empty() && p != ".." && p != ".")
}

pub fn load(fivem_app: &Path) -> Result<Manifest, String> {
    let text = fs::read_to_string(fivem_app.join("content_index.xml")).map_err(|e| format!("content_index.xml: {e}"))?;
    parse_manifest(&text)
}

pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut f = fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    Missing,
    SizeMismatch,
    HashMismatch,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BadFile {
    pub file: ManifestFile,
    pub path: PathBuf,
    pub problem: Problem,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IntegrityReport {
    pub checked: u32,
    pub bad: Vec<BadFile>,
    /// Files in `citizen\` that FiveM does not ship (mods, editors).
    pub extras: Vec<PathBuf>,
    pub hashed: bool,
}

/// `deep` = SHA-256 of every file (full scan); otherwise existence + size.
pub fn verify(fivem_app: &Path, manifest: &Manifest, deep: bool) -> IntegrityReport {
    let mut r = IntegrityReport { hashed: deep, ..Default::default() };
    for f in &manifest.files {
        let path = fivem_app.join(&f.rel);
        r.checked += 1;
        let problem = match fs::metadata(&path) {
            Err(_) => Some(Problem::Missing),
            Ok(m) if m.len() != f.size => Some(Problem::SizeMismatch),
            Ok(_) if deep => match sha256_file(&path) {
                Ok(h) if h == f.sha256 => None,
                _ => Some(Problem::HashMismatch),
            },
            Ok(_) => None,
        };
        if let Some(problem) = problem {
            r.bad.push(BadFile { file: f.clone(), path, problem });
        }
    }
    r.extras = citizen_extras(fivem_app, manifest);
    r
}

pub fn citizen_extras(fivem_app: &Path, manifest: &Manifest) -> Vec<PathBuf> {
    let known: HashSet<String> = manifest.files.iter().map(|f| f.rel.to_ascii_lowercase()).collect();
    let citizen = fivem_app.join("citizen");
    let mut extras: Vec<PathBuf> = l911_core::fsutil::walk_files(&citizen)
        .unwrap_or_default()
        .into_iter()
        .filter(|p| {
            p.strip_prefix(fivem_app)
                .map(|rel| !known.contains(&rel.to_string_lossy().replace('/', "\\").to_ascii_lowercase()))
                .unwrap_or(false)
        })
        .collect();
    extras.sort();
    extras
}

/// Writes a manifest for a fake FiveM.app (tests).
pub fn write_manifest_for(fivem_app: &Path, rels: &[&str], version: &str) -> Manifest {
    let mut entries = String::new();
    let mut m = Manifest { version: Some(version.into()), files: vec![] };
    for rel in rels {
        let p = fivem_app.join(rel);
        let size = fs::metadata(&p).unwrap().len();
        let sha = sha256_file(&p).unwrap();
        entries.push_str(&format!(
            "\t<ContentFile Name=\"{}\" Size=\"{size}\" SHA1Hash=\"00\" SHA256Hash=\"{}\" CompressedSize=\"1\"></ContentFile>\n",
            rel.replace('\\', "/"),
            sha.to_ascii_uppercase()
        ));
        m.files.push(ManifestFile { rel: rel.replace('/', "\\"), size, sha256: sha });
    }
    let xml = format!("<Caches><Cache ID=\"fivereborn\" Version=\"{version}\"><![CDATA[<CacheInfo>\n{entries}</CacheInfo>]]></Cache></Caches>");
    fs::write(fivem_app.join("content_index.xml"), xml).unwrap();
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_real_shape_with_cdata() {
        let xml = r#"<Caches><Cache ID="fivereborn" Version="1268100116"><![CDATA[<CacheInfo>
	<ContentFile Name="CitiLaunch_TLSDummy.dll" Size="150112" SHA1Hash="3ED7" SHA256Hash="D23BFD03E8730B628131840A3B4EFEED1D1DE54431DE5CDD48B7E1D2730F90DC" CompressedSize="54384"></ContentFile>
	<ContentFile Name="citizen/common/data/gameconfig.xml" Size="10" SHA1Hash="AA" SHA256Hash="AB" CompressedSize="1"></ContentFile>
	<ContentFile Name="../evil.dll" Size="1" SHA1Hash="AA" SHA256Hash="AB" CompressedSize="1"></ContentFile>
</CacheInfo>]]></Cache></Caches>"#;
        let m = parse_manifest(xml).unwrap();
        assert_eq!(m.version.as_deref(), Some("1268100116"));
        assert_eq!(m.files.len(), 2, "path escaping entries are dropped");
        assert_eq!(m.files[1].rel, "citizen\\common\\data\\gameconfig.xml");
        assert!(m.files[0].sha256.starts_with("d23bfd"));
    }

    #[test]
    fn detects_missing_size_hash_and_extras() {
        let tmp = tempfile::tempdir().unwrap();
        let app = tmp.path();
        fs::create_dir_all(app.join("citizen/common/data")).unwrap();
        fs::write(app.join("a.dll"), b"aaaa").unwrap();
        fs::write(app.join("citizen/common/data/gameconfig.xml"), b"<x/>").unwrap();
        fs::write(app.join("citizen/b.dll"), b"bbbb").unwrap();
        let m = write_manifest_for(app, &["a.dll", "citizen/common/data/gameconfig.xml", "citizen/b.dll"], "1");
        assert!(verify(app, &m, true).bad.is_empty());

        fs::write(app.join("a.dll"), b"aaaX").unwrap(); // same size, other content
        fs::write(app.join("citizen/b.dll"), b"b").unwrap();
        fs::remove_file(app.join("citizen/common/data/gameconfig.xml")).unwrap();
        fs::write(app.join("citizen/common/data/visualsettings.dat"), b"vs").unwrap();
        let quick = verify(app, &m, false);
        assert_eq!(quick.bad.len(), 2, "quick scan sees size and existence only");
        let deep = verify(app, &m, true);
        let problems: Vec<Problem> = deep.bad.iter().map(|b| b.problem).collect();
        assert_eq!(problems, vec![Problem::HashMismatch, Problem::Missing, Problem::SizeMismatch]);
        assert_eq!(deep.extras, vec![app.join("citizen\\common\\data\\visualsettings.dat")]);
    }
}
