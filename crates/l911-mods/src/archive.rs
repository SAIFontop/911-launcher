//! What the mods section needs from GTA archives, behind a trait.
//!
//! Production: [`SidecarArchives`] → the `gtaformats` sidecar owned by `l911-files`
//! (PROTOCOL.md). Tests: [`ZipArchives`] treats a `.rpf` as a zip (same operations, byte-exact,
//! no game keys), so the transaction tests run everywhere; the OIV test also runs against the real
//! sidecar when `gtaformats.exe` is present.

use crate::error::{ModsError, Result};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlbInfo {
    pub meshes: u32,
    pub vertices: u32,
    pub triangles: u32,
}

#[async_trait]
pub trait Archives: Send + Sync {
    /// Is the backend usable (sidecar found)?
    async fn available(&self) -> bool;
    /// Writes `entry` of `archive` to `out`. `Ok(false)` = the entry does not exist.
    async fn extract(&self, archive: &Path, entry: &str, out: &Path) -> Result<bool>;
    /// Adds or replaces `entry` with the bytes of `file`, editing `archive` in place.
    async fn put(&self, archive: &Path, entry: &str, file: &Path) -> Result<()>;
    /// Removes `entry` (a missing entry is not an error).
    async fn delete(&self, archive: &Path, entry: &str) -> Result<()>;
    /// File entries (lowercase `/` paths), recursive through nested archives.
    async fn list(&self, archive: &Path) -> Result<Vec<String>>;
    /// Structural problems (empty = fine).
    async fn validate(&self, archive: &Path) -> Result<Vec<String>>;
    /// Builds a new archive from `(entry, file)` pairs.
    async fn create(&self, out: &Path, files: &[(String, PathBuf)]) -> Result<()>;
    /// `ydr.to_gltf` (weapon preview).
    async fn ydr_to_glb(&self, archive: &Path, entry: &str, out: &Path) -> Result<GlbInfo>;
}

// ------------------------------------------------------------------ sidecar

pub struct SidecarArchives {
    pub sidecar: l911_files::sidecar::Sidecar,
}

impl SidecarArchives {
    async fn call(&self, method: &str, params: Value) -> Result<Value> {
        Ok(self.sidecar.call(method, params).await?)
    }
}

#[async_trait]
impl Archives for SidecarArchives {
    async fn available(&self) -> bool {
        self.sidecar.exe().is_some()
    }

    async fn extract(&self, archive: &Path, entry: &str, out: &Path) -> Result<bool> {
        match self.call("rpf.extract", json!({ "path": archive, "entry": entry, "out": out })).await {
            Ok(_) => Ok(true),
            Err(ModsError::Sidecar { code, .. }) if code == "rpf.entry_not_found" => Ok(false),
            Err(e) => Err(e),
        }
    }

    async fn put(&self, archive: &Path, entry: &str, file: &Path) -> Result<()> {
        self.call("rpf.replace", json!({ "path": archive, "entry": entry, "file": file })).await?;
        Ok(())
    }

    async fn delete(&self, archive: &Path, entry: &str) -> Result<()> {
        match self.call("rpf.delete", json!({ "path": archive, "entry": entry })).await {
            Ok(_) => Ok(()),
            Err(ModsError::Sidecar { code, .. }) if code == "rpf.entry_not_found" => Ok(()),
            Err(e) => Err(e),
        }
    }

    async fn list(&self, archive: &Path) -> Result<Vec<String>> {
        let v = self.call("rpf.list", json!({ "path": archive, "recursive": true })).await?;
        Ok(v["entries"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter(|e| matches!(e["kind"].as_str(), Some("file" | "resource")))
                    .filter_map(|e| e["path"].as_str().map(|p| p.to_ascii_lowercase()))
                    .collect()
            })
            .unwrap_or_default())
    }

    async fn validate(&self, archive: &Path) -> Result<Vec<String>> {
        let v = self.call("rpf.validate", json!({ "path": archive, "deep": false })).await?;
        Ok(v["problems"]
            .as_array()
            .map(|a| a.iter().map(|p| format!("{}: {}", p["entry"].as_str().unwrap_or(""), p["code"].as_str().unwrap_or(""))).collect())
            .unwrap_or_default())
    }

    async fn create(&self, out: &Path, files: &[(String, PathBuf)]) -> Result<()> {
        let files: Vec<Value> = files.iter().map(|(e, f)| json!({ "entry": e, "file": f })).collect();
        self.call("rpf.create", json!({ "out": out, "encryption": "open", "files": files })).await?;
        Ok(())
    }

    async fn ydr_to_glb(&self, archive: &Path, entry: &str, out: &Path) -> Result<GlbInfo> {
        let v = self.call("ydr.to_gltf", json!({ "path": archive, "entry": entry, "out": out, "lod": "high" })).await?;
        Ok(GlbInfo {
            meshes: v["meshes"].as_u64().unwrap_or(0) as u32,
            vertices: v["vertices"].as_u64().unwrap_or(0) as u32,
            triangles: v["triangles"].as_u64().unwrap_or(0) as u32,
        })
    }
}

// ------------------------------------------------------------------ zip-backed fake (tests, dev)

/// An "RPF" that is a zip file (stored, deterministic timestamps). Nested archives are not modelled:
/// an entry path is just a path. Writes refuse anything under `protected` (the fake GTA folder),
/// like the sidecar's write guard.
pub struct ZipArchives {
    pub protected: Option<PathBuf>,
}

fn zip_read_all(archive: &Path) -> Result<Vec<(String, Vec<u8>)>> {
    let f = std::fs::File::open(archive).map_err(ModsError::io(archive))?;
    let mut z = zip::ZipArchive::new(f)?;
    let mut out = Vec::new();
    for i in 0..z.len() {
        let mut e = z.by_index(i)?;
        if e.is_dir() {
            continue;
        }
        let mut b = Vec::new();
        e.read_to_end(&mut b).map_err(ModsError::io(archive))?;
        out.push((e.name().to_string(), b));
    }
    Ok(out)
}

/// Writes entries sorted by name with fixed timestamps: same content → same bytes.
pub fn zip_write_all(archive: &Path, entries: &mut [(String, Vec<u8>)]) -> Result<()> {
    entries.sort_by_key(|a| a.0.to_ascii_lowercase());
    let tmp = l911_core::fsutil::temp_sibling(archive);
    {
        let f = std::fs::File::create(&tmp).map_err(ModsError::io(&tmp))?;
        let mut z = zip::ZipWriter::new(f);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored)
            .last_modified_time(zip::DateTime::default());
        for (name, data) in entries.iter() {
            z.start_file(name.as_str(), opts)?;
            z.write_all(data).map_err(ModsError::io(archive))?;
        }
        z.finish()?;
    }
    l911_core::fsutil::replace_file(&tmp, archive)?;
    Ok(())
}

impl ZipArchives {
    fn guard(&self, p: &Path) -> Result<()> {
        if let Some(g) = &self.protected {
            if crate::layout::is_under(p, g) {
                return Err(ModsError::Sidecar { code: "rpf.write_refused".into(), message: format!("{} is inside the GTA folder", p.display()) });
            }
        }
        Ok(())
    }
}

#[async_trait]
impl Archives for ZipArchives {
    async fn available(&self) -> bool {
        true
    }

    async fn extract(&self, archive: &Path, entry: &str, out: &Path) -> Result<bool> {
        self.guard(out)?;
        let all = zip_read_all(archive)?;
        match all.into_iter().find(|(n, _)| n.eq_ignore_ascii_case(entry)) {
            Some((_, b)) => {
                if let Some(d) = out.parent() {
                    std::fs::create_dir_all(d).map_err(ModsError::io(d))?;
                }
                std::fs::write(out, b).map_err(ModsError::io(out))?;
                Ok(true)
            }
            None => Ok(false),
        }
    }

    async fn put(&self, archive: &Path, entry: &str, file: &Path) -> Result<()> {
        self.guard(archive)?;
        let data = std::fs::read(file).map_err(ModsError::io(file))?;
        let mut all = zip_read_all(archive)?;
        match all.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(entry)) {
            Some(e) => e.1 = data,
            None => all.push((entry.to_string(), data)),
        }
        zip_write_all(archive, &mut all)
    }

    async fn delete(&self, archive: &Path, entry: &str) -> Result<()> {
        self.guard(archive)?;
        let mut all = zip_read_all(archive)?;
        all.retain(|(n, _)| !n.eq_ignore_ascii_case(entry));
        zip_write_all(archive, &mut all)
    }

    async fn list(&self, archive: &Path) -> Result<Vec<String>> {
        Ok(zip_read_all(archive)?.into_iter().map(|(n, _)| n.to_ascii_lowercase()).collect())
    }

    async fn validate(&self, archive: &Path) -> Result<Vec<String>> {
        Ok(match zip_read_all(archive) {
            Ok(_) => Vec::new(),
            Err(e) => vec![e.to_string()],
        })
    }

    async fn create(&self, out: &Path, files: &[(String, PathBuf)]) -> Result<()> {
        self.guard(out)?;
        let mut all = Vec::new();
        for (e, f) in files {
            all.push((e.clone(), std::fs::read(f).map_err(ModsError::io(f))?));
        }
        zip_write_all(out, &mut all)
    }

    async fn ydr_to_glb(&self, archive: &Path, entry: &str, out: &Path) -> Result<GlbInfo> {
        if !self.extract(archive, entry, out).await? {
            return Err(ModsError::Sidecar { code: "rpf.entry_not_found".into(), message: entry.into() });
        }
        Ok(GlbInfo { meshes: 1, vertices: 3, triangles: 1 })
    }
}
