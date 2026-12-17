//! Small filesystem helpers shared by every module: atomic writes and streaming BLAKE3.

use crate::error::{CoreError, Result};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// Files at least this big are hashed with memory-mapping + rayon (multi-threaded BLAKE3).
pub const PARALLEL_HASH_THRESHOLD: u64 = 16 * 1024 * 1024;

/// Unix time in milliseconds. Every `at`/`created_at` field in core uses this unit.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Temp file next to `target` (same directory = same volume, so `rename` is atomic).
pub fn temp_sibling(target: &Path) -> PathBuf {
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    target.with_file_name(format!(".{name}.l911tmp-{}", uuid::Uuid::new_v4().simple()))
}

/// Writes `bytes` to `target` atomically: temp file in the same directory, fsync, rename.
pub fn write_atomic(target: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(dir) = target.parent() {
        fs::create_dir_all(dir).map_err(CoreError::io(dir))?;
    }
    let tmp = temp_sibling(target);
    let res = (|| -> std::io::Result<()> {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        Ok(())
    })();
    if let Err(e) = res {
        let _ = fs::remove_file(&tmp);
        return Err(CoreError::io(target)(e));
    }
    replace_file(&tmp, target)
}

/// Serializes `value` as pretty JSON and writes it atomically.
pub fn write_json_atomic<T: serde::Serialize>(target: &Path, value: &T) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(value)?;
    write_atomic(target, &bytes)
}

/// Moves `tmp` over `target` (replacing it). Cleans `tmp` up on failure.
pub fn replace_file(tmp: &Path, target: &Path) -> Result<()> {
    // std::fs::rename uses MoveFileExW(MOVEFILE_REPLACE_EXISTING) on Windows.
    // A target that is briefly locked (antivirus, indexer) gets a few retries.
    let mut last = None;
    for attempt in 0..5 {
        match fs::rename(tmp, target) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last = Some(e);
                std::thread::sleep(std::time::Duration::from_millis(20 * (attempt + 1)));
            }
        }
    }
    let _ = fs::remove_file(tmp);
    Err(CoreError::io(target)(last.expect("at least one attempt")))
}

/// BLAKE3 of a file, streamed (never loads the file into RAM).
/// Large files use memory-mapped, multi-threaded hashing.
pub fn hash_file(path: &Path) -> Result<(String, u64)> {
    let meta = fs::metadata(path).map_err(CoreError::io(path))?;
    let mut hasher = blake3::Hasher::new();
    if meta.len() >= PARALLEL_HASH_THRESHOLD {
        hasher.update_mmap_rayon(path).map_err(CoreError::io(path))?;
    } else {
        let f = fs::File::open(path).map_err(CoreError::io(path))?;
        hasher.update_reader(f).map_err(CoreError::io(path))?;
    }
    Ok((hasher.finalize().to_hex().to_string(), meta.len()))
}

/// Copies `src` to `dst_tmp` while hashing the bytes actually copied. Returns (hash, size).
pub fn copy_hashing(src: &Path, dst_tmp: &Path) -> Result<(String, u64)> {
    let mut input = fs::File::open(src).map_err(CoreError::io(src))?;
    let mut out = fs::File::create(dst_tmp).map_err(CoreError::io(dst_tmp))?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; 1024 * 1024];
    let mut total = 0u64;
    loop {
        let n = input.read(&mut buf).map_err(CoreError::io(src))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        out.write_all(&buf[..n]).map_err(CoreError::io(dst_tmp))?;
        total += n as u64;
    }
    out.sync_all().map_err(CoreError::io(dst_tmp))?;
    Ok((hasher.finalize().to_hex().to_string(), total))
}

/// mtime in ms (0 when unavailable).
pub fn mtime_ms(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// All regular files under `root` (or `root` itself if it is a file), sorted. Symlinks are not followed.
pub fn walk_files(root: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    let meta = match fs::symlink_metadata(root) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
        Err(e) => return Err(CoreError::io(root)(e)),
    };
    if meta.is_file() {
        out.push(root.to_path_buf());
        return Ok(out);
    }
    if !meta.is_dir() {
        return Ok(out);
    }
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).map_err(CoreError::io(&dir))? {
            let entry = entry.map_err(CoreError::io(&dir))?;
            let ft = entry.file_type().map_err(CoreError::io(entry.path()))?;
            if ft.is_dir() {
                stack.push(entry.path());
            } else if ft.is_file() {
                let p = entry.path();
                if !is_temp_name(&p) {
                    out.push(p);
                }
            }
        }
    }
    out.sort();
    Ok(out)
}

fn is_temp_name(p: &Path) -> bool {
    p.file_name().map(|n| n.to_string_lossy().contains(".l911tmp-")).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_write_replaces_and_leaves_no_temp() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.json");
        write_atomic(&p, b"one").unwrap();
        write_atomic(&p, b"two").unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"two");
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1);
    }

    #[test]
    fn hash_streaming_matches_oneshot() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("big.bin");
        let data: Vec<u8> = (0..(PARALLEL_HASH_THRESHOLD as usize + 12345)).map(|i| (i % 251) as u8).collect();
        fs::write(&p, &data).unwrap();
        let (h, n) = hash_file(&p).unwrap();
        assert_eq!(n as usize, data.len());
        assert_eq!(h, blake3::hash(&data).to_hex().to_string());
    }
}
