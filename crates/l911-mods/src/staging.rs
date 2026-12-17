//! Step 1 (import into an isolated staging folder) and the security part of step 3 (SYSTEM.md 2.3.4).
//!
//! - zip / `.oiv` (a zip) / a folder / a single file;
//! - Zip Slip: any entry whose path is absolute, has a drive or `..` → the whole package is refused;
//! - size: declared total > limit, or a suspicious compression ratio → refused **before** writing;
//!   while writing, an entry may never produce more bytes than it declared;
//! - executables / scripts → refused; `.dll`/`.asi` → red warning + explicit consent;
//! - every file is hashed (BLAKE3) while it is copied.

use crate::error::{ModsError, Result};
use crate::layout::join_rel;
use crate::model::{Severity, StagedFile, Warning};
use std::io::{Read, Write};
use std::path::Path;

/// Refused outright (spec + the other Windows script/installer types).
pub const BLOCKED_EXT: &[&str] = &["exe", "bat", "cmd", "com", "ps1", "psm1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "scr", "msi", "msp", "hta", "lnk", "reg", "pif", "cpl", "jar"];
/// Need explicit consent (FiveM usually refuses them on servers).
pub const PLUGIN_EXT: &[&str] = &["dll", "asi"];
/// Not installed, never a target.
pub const IGNORED_EXT: &[&str] = &["txt", "md", "pdf", "url", "html", "htm", "rtf", "doc", "docx", "nfo", "png", "jpg", "jpeg", "webp", "gif", "bmp"];
pub const NESTED_ARCHIVE_EXT: &[&str] = &["zip", "rar", "7z", "oiv", "tar", "gz"];

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub max_total: u64,
    /// uncompressed / compressed above this (for entries > 1 MiB) = compression bomb.
    pub max_ratio: u64,
    pub max_entries: usize,
}

impl Limits {
    pub fn with_gb(gb: u32) -> Limits {
        Limits { max_total: u64::from(gb.max(1)) * 1024 * 1024 * 1024, max_ratio: 200, max_entries: 200_000 }
    }
}

pub fn ext_of(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
}

pub struct Imported {
    pub files: Vec<StagedFile>,
    pub source_hash: String,
    pub warnings: Vec<Warning>,
}

/// Copies `src` into `dest` (an empty folder). On any refusal `dest` is removed.
pub fn import(src: &Path, dest: &Path, limits: Limits) -> Result<Imported> {
    let r = import_inner(src, dest, limits);
    if r.is_err() {
        let _ = std::fs::remove_dir_all(dest);
    }
    r
}

fn import_inner(src: &Path, dest: &Path, limits: Limits) -> Result<Imported> {
    std::fs::create_dir_all(dest).map_err(ModsError::io(dest))?;
    let mut warnings = Vec::new();
    let mut files = Vec::new();
    let source_hash;
    if src.is_dir() {
        let all = l911_core::fsutil::walk_files(src)?;
        if all.len() > limits.max_entries {
            return Err(ModsError::Rejected(format!("too_many_files: {}", all.len())));
        }
        let total: u64 = all.iter().filter_map(|p| p.metadata().ok()).map(|m| m.len()).sum();
        if total > limits.max_total {
            return Err(ModsError::Rejected(format!("too_large: {total} bytes")));
        }
        for p in all {
            if p.symlink_metadata().map(|m| m.file_type().is_symlink()).unwrap_or(false) {
                warnings.push(Warning::new("symlink_skipped", Severity::Warn, Some(&p.display().to_string()), None));
                continue;
            }
            let rel = p.strip_prefix(src).map_err(|_| ModsError::Rejected("path_escape".into()))?.to_string_lossy().replace('\\', "/");
            let mut f = std::fs::File::open(&p).map_err(ModsError::io(&p))?;
            files.push(write_staged(dest, &rel, &mut f, u64::MAX)?);
        }
        let mut h = blake3::Hasher::new();
        let mut sorted: Vec<&StagedFile> = files.iter().collect();
        sorted.sort_by(|a, b| a.path.cmp(&b.path));
        for f in sorted {
            h.update(f.path.as_bytes());
            h.update(f.hash.as_bytes());
        }
        source_hash = h.finalize().to_hex().to_string();
    } else {
        let ext = ext_of(&src.to_string_lossy());
        source_hash = l911_core::fsutil::hash_file(src)?.0;
        match ext.as_str() {
            "zip" | "oiv" => files = unzip(src, dest, limits)?,
            "rar" | "7z" | "tar" | "gz" => return Err(ModsError::ArchiveUnsupported(ext)),
            _ => {
                let name = src.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "file".into());
                let mut f = std::fs::File::open(src).map_err(ModsError::io(src))?;
                if f.metadata().map(|m| m.len()).unwrap_or(0) > limits.max_total {
                    return Err(ModsError::Rejected("too_large".into()));
                }
                files.push(write_staged(dest, &name, &mut f, u64::MAX)?);
            }
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(Imported { files, source_hash, warnings })
}

fn unzip(src: &Path, dest: &Path, limits: Limits) -> Result<Vec<StagedFile>> {
    let f = std::fs::File::open(src).map_err(ModsError::io(src))?;
    let mut z = zip::ZipArchive::new(f).map_err(|e| ModsError::Rejected(format!("not_an_archive: {e}")))?;
    if z.len() > limits.max_entries {
        return Err(ModsError::Rejected(format!("too_many_files: {}", z.len())));
    }
    // Pass 1: names and declared sizes, nothing written yet.
    let mut total: u64 = 0;
    for i in 0..z.len() {
        let e = z.by_index_raw(i)?;
        let name = e.name().to_string();
        if e.enclosed_name().is_none() || name.contains(':') || name.starts_with('/') || name.starts_with('\\') || name.split(['/', '\\']).any(|s| s == "..") {
            return Err(ModsError::Rejected(format!("zip_slip: {name}")));
        }
        total = total.saturating_add(e.size());
        if e.size() > 1024 * 1024 && e.compressed_size() > 0 && e.size() / e.compressed_size().max(1) > limits.max_ratio {
            return Err(ModsError::Rejected(format!("compression_bomb: {name}")));
        }
    }
    if total > limits.max_total {
        return Err(ModsError::Rejected(format!("too_large: {total} bytes")));
    }
    // Pass 2: extract, never more than declared.
    let mut out = Vec::new();
    for i in 0..z.len() {
        let mut e = z.by_index(i)?;
        if e.is_dir() {
            continue;
        }
        let name = e.name().replace('\\', "/");
        let declared = e.size();
        out.push(write_staged(dest, &name, &mut e, declared)?);
    }
    Ok(out)
}

/// Streams `r` into `dest/rel` while hashing; refuses more than `cap` bytes.
fn write_staged(dest: &Path, rel: &str, r: &mut dyn Read, cap: u64) -> Result<StagedFile> {
    let path = join_rel(dest, rel)?;
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(ModsError::io(d))?;
    }
    let mut out = std::fs::File::create(&path).map_err(ModsError::io(&path))?;
    let mut h = blake3::Hasher::new();
    let mut buf = vec![0u8; 256 * 1024];
    let mut n: u64 = 0;
    loop {
        let k = r.read(&mut buf).map_err(ModsError::io(&path))?;
        if k == 0 {
            break;
        }
        n += k as u64;
        if n > cap {
            return Err(ModsError::Rejected(format!("compression_bomb: {rel} is larger than declared")));
        }
        h.update(&buf[..k]);
        out.write_all(&buf[..k]).map_err(ModsError::io(&path))?;
    }
    Ok(StagedFile { path: rel.trim_start_matches('/').to_string(), size: n, hash: h.finalize().to_hex().to_string() })
}

/// Security scan of the staged files. `Err` = refused.
pub fn scan(files: &[StagedFile]) -> Result<Vec<Warning>> {
    let mut w = Vec::new();
    for f in files {
        let ext = ext_of(&f.path);
        if BLOCKED_EXT.contains(&ext.as_str()) {
            return Err(ModsError::Rejected(format!("executable: {}", f.path)));
        }
        if PLUGIN_EXT.contains(&ext.as_str()) {
            w.push(Warning::new("plugin", Severity::Danger, Some(&f.path), None));
        }
        if NESTED_ARCHIVE_EXT.contains(&ext.as_str()) {
            w.push(Warning::new("nested_archive", Severity::Warn, Some(&f.path), None));
        }
        if f.size == 0 && !IGNORED_EXT.contains(&ext.as_str()) {
            w.push(Warning::new("empty_file", Severity::Warn, Some(&f.path), None));
        }
    }
    Ok(w)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn make_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let f = std::fs::File::create(path).unwrap();
        let mut z = zip::ZipWriter::new(f);
        let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (n, d) in entries {
            z.start_file(*n, o).unwrap();
            z.write_all(d).unwrap();
        }
        z.finish().unwrap();
    }

    #[test]
    fn zip_slip_is_refused_before_writing() {
        let t = tempfile::tempdir().unwrap();
        let src = t.path().join("evil.zip");
        make_zip(&src, &[("ok.meta", b"x"), ("../../escape.txt", b"boom")]);
        let dest = t.path().join("stage");
        let e = import(&src, &dest, Limits::with_gb(20)).err().unwrap();
        assert!(matches!(e, ModsError::Rejected(ref m) if m.starts_with("zip_slip")), "{e}");
        assert!(!dest.exists());
        assert!(!t.path().join("escape.txt").exists());
    }

    #[test]
    fn compression_bomb_is_refused() {
        let t = tempfile::tempdir().unwrap();
        let src = t.path().join("bomb.zip");
        let zeros = vec![0u8; 8 * 1024 * 1024];
        make_zip(&src, &[("zeros.dat", &zeros)]);
        let e = import(&src, &t.path().join("s"), Limits::with_gb(20)).err().unwrap();
        assert!(matches!(e, ModsError::Rejected(ref m) if m.starts_with("compression_bomb")), "{e}");
        // Same file under a tiny total limit is refused for size.
        let small = Limits { max_total: 1024, max_ratio: u64::MAX, max_entries: 10 };
        let e = import(&src, &t.path().join("s2"), small).err().unwrap();
        assert!(matches!(e, ModsError::Rejected(ref m) if m.starts_with("too_large")), "{e}");
    }

    #[test]
    fn executables_are_refused_and_plugins_flagged() {
        let mk = |p: &str| StagedFile { path: p.into(), size: 3, hash: "h".into() };
        assert!(matches!(scan(&[mk("a/setup.exe")]), Err(ModsError::Rejected(_))));
        for bad in ["x.bat", "x.ps1", "x.vbs", "x.scr", "x.cmd"] {
            assert!(scan(&[mk(bad)]).is_err(), "{bad}");
        }
        let w = scan(&[mk("plugins/cam.asi"), mk("x.dll"), mk("readme.txt")]).unwrap();
        assert_eq!(w.iter().filter(|w| w.code == "plugin" && w.severity == Severity::Danger).count(), 2);
    }

    #[test]
    fn folder_and_single_file_import_hash_every_file() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("pkg");
        std::fs::create_dir_all(d.join("sub")).unwrap();
        std::fs::write(d.join("sub/a.meta"), b"<a/>").unwrap();
        let r = import(&d, &t.path().join("s"), Limits::with_gb(1)).unwrap();
        assert_eq!(r.files.len(), 1);
        assert_eq!(r.files[0].path, "sub/a.meta");
        assert_eq!(r.files[0].hash, blake3::hash(b"<a/>").to_hex().to_string());
        let one = import(&d.join("sub/a.meta"), &t.path().join("s1"), Limits::with_gb(1)).unwrap();
        assert_eq!(one.files[0].path, "a.meta");
        assert!(import(&t.path().join("x.rar"), &t.path().join("s3"), Limits::with_gb(1)).is_err());
    }
}
