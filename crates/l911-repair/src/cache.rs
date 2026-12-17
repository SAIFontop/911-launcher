//! FiveM cache: sizes, health and cleaning (SYSTEM.md 2.4 "تنظيف الكاش", findings §1–3).
//!
//! Safety rules, all tested:
//! - only folders from [`FOLDERS`] are cleaned, by exact name, inside `<FiveM.app>\data`;
//! - `game-storage` is never cleaned, and any path that contains a `game-storage` component is refused;
//! - links (symlinks, junctions) are never followed: the link itself is removed, its target untouched;
//! - the cache is not backed up (FiveM rebuilds it); its size is shown before deleting.

use crate::model::{CacheFolder, CacheInfo, CacheLevel, CleanReport};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime};

/// The folder that must never be touched.
pub const PROTECTED: &str = "game-storage";

/// Every known folder of `data\` and the lowest level that cleans it.
pub const FOLDERS: &[(&str, Option<CacheLevel>)] = &[
    ("cache", Some(CacheLevel::Light)),
    ("server-cache", Some(CacheLevel::Light)),
    ("server-cache-cl2", Some(CacheLevel::Light)),
    ("server-cache-priv", Some(CacheLevel::Full)),
    ("server-cache-priv-cl2", Some(CacheLevel::Full)),
    ("nui-storage", Some(CacheLevel::Full)),
    ("nui-storage-cl2", Some(CacheLevel::Full)),
    (PROTECTED, None),
];

/// Entries of `data\cache` kept by every clean (zero-byte preference markers, findings §1.1).
pub const KEEP_IN_CACHE: &[&str] = &["launcher_skip_mtl2"];

/// `unconfirmed\` partial downloads older than this are reported as stale.
pub const STALE_UNCONFIRMED: Duration = Duration::from_secs(7 * 24 * 3600);

pub fn included(folder_level: Option<CacheLevel>, level: CacheLevel) -> bool {
    match (folder_level, level) {
        (None, _) => false,
        (Some(CacheLevel::Light), _) => true,
        (Some(CacheLevel::Full), CacheLevel::Full) => true,
        (Some(CacheLevel::Full), CacheLevel::Light) => false,
    }
}

/// True for anything under `game-storage` (case-insensitive component match).
pub fn is_protected(path: &Path) -> bool {
    path.components().any(|c| matches!(c, Component::Normal(n) if n.to_string_lossy().eq_ignore_ascii_case(PROTECTED)))
}

fn is_link(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

/// Size and file count of a tree, without following links.
pub fn measure(dir: &Path) -> (u64, u32) {
    let mut bytes = 0u64;
    let mut files = 0u32;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            // DirEntry metadata comes from the directory listing on Windows (no file open, no link
            // follow): ~20x faster than symlink_metadata on 17k cache files.
            let Ok(meta) = e.metadata() else { continue };
            if is_link(&meta) {
                continue;
            }
            if meta.is_dir() {
                stack.push(e.path());
            } else {
                bytes += meta.len();
                files += 1;
            }
        }
    }
    (bytes, files)
}

/// Sizes of every folder. `only_light` skips walking the big full-level folders (quick scan).
pub fn info(data_dir: &Path, only_light: bool) -> CacheInfo {
    let mut folders = Vec::new();
    let (mut light, mut full_extra, mut protected) = (0u64, 0u64, 0u64);
    for (name, level) in FOLDERS {
        let path = data_dir.join(name);
        let exists = path.is_dir();
        let skip = only_light && *level != Some(CacheLevel::Light);
        let (bytes, files) = if exists && !skip { measure(&path) } else { (0, 0) };
        match level {
            Some(CacheLevel::Light) => light += bytes,
            Some(CacheLevel::Full) => full_extra += bytes,
            None => protected += bytes,
        }
        folders.push(CacheFolder { name: name.to_string(), level: *level, exists, bytes, files });
    }
    CacheInfo {
        data_dir: data_dir.display().to_string(),
        folders,
        light_bytes: light,
        full_bytes: light + full_extra,
        protected_bytes: protected,
        measured_at: l911_core::now_ms(),
        full_measured: !only_light,
        size_bytes: light,
        limit_bytes: 0,
        cleanable_bytes: light,
    }
}

/// Deletes the cache folders of `level`. Never touches `game-storage`, never follows links.
pub fn clean(data_dir: &Path, level: CacheLevel) -> CleanReport {
    let mut report = CleanReport::default();
    for (name, folder_level) in FOLDERS {
        if !included(*folder_level, level) || name.eq_ignore_ascii_case(PROTECTED) {
            continue;
        }
        let root = data_dir.join(name);
        let Ok(meta) = fs::symlink_metadata(&root) else { continue };
        if is_link(&meta) || !meta.is_dir() {
            // A cache folder that is itself a link is not ours to empty.
            report.failed.push(root.display().to_string());
            continue;
        }
        let keep: &[&str] = if *name == "cache" { KEEP_IN_CACHE } else { &[] };
        let Ok(rd) = fs::read_dir(&root) else { continue };
        for e in rd.flatten() {
            let fname = e.file_name().to_string_lossy().to_string();
            if keep.iter().any(|k| k.eq_ignore_ascii_case(&fname)) {
                report.kept.push(e.path().display().to_string());
                continue;
            }
            remove_tree(&e.path(), &mut report);
        }
    }
    report
}

fn remove_tree(path: &Path, report: &mut CleanReport) {
    if is_protected(path) {
        report.failed.push(path.display().to_string());
        return;
    }
    let Ok(meta) = fs::symlink_metadata(path) else { return };
    if is_link(&meta) {
        // Remove the link only. A directory link (junction / dir symlink) is removed with remove_dir.
        let r = if meta.is_dir() || fs::remove_file(path).is_err() { fs::remove_dir(path) } else { Ok(()) };
        if r.is_err() && fs::symlink_metadata(path).is_ok() {
            report.failed.push(path.display().to_string());
        }
        return;
    }
    if meta.is_dir() {
        if let Ok(rd) = fs::read_dir(path) {
            for e in rd.flatten() {
                remove_tree(&e.path(), report);
            }
        }
        if fs::remove_dir(path).is_err() {
            report.failed.push(path.display().to_string());
        }
    } else {
        let len = meta.len();
        match fs::remove_file(path) {
            Ok(()) => {
                report.freed_bytes += len;
                report.deleted_files += 1;
            }
            Err(_) => {
                // Read-only attribute: clear it once and retry.
                let mut perm = meta.permissions();
                #[allow(clippy::permissions_set_readonly_false)]
                perm.set_readonly(false);
                if fs::set_permissions(path, perm).is_ok() && fs::remove_file(path).is_ok() {
                    report.freed_bytes += len;
                    report.deleted_files += 1;
                } else {
                    report.failed.push(path.display().to_string());
                }
            }
        }
    }
}

// ---------------------------------------------------------------- health

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CacheHealth {
    /// Evidence lines of real corruption (→ full clean).
    pub problems: Vec<String>,
    pub stale_unconfirmed: u32,
    pub stale_bytes: u64,
}

/// Checks a LevelDB folder: `CURRENT` must name an existing manifest. An encrypted index (binary
/// `CURRENT`, as in `server-cache-priv`) can only be checked for presence.
pub fn check_leveldb(db: &Path) -> Option<String> {
    if !db.is_dir() {
        return None; // FiveM creates it on the next join.
    }
    let current = db.join("CURRENT");
    let bytes = match fs::read(&current) {
        Ok(b) => b,
        Err(_) => return Some(format!("{}: CURRENT missing", db.display())),
    };
    if bytes.is_empty() {
        return Some(format!("{}: CURRENT empty", db.display()));
    }
    let has_any_manifest = fs::read_dir(db)
        .map(|rd| rd.flatten().any(|e| e.file_name().to_string_lossy().starts_with("MANIFEST-")))
        .unwrap_or(false);
    match std::str::from_utf8(&bytes).map(str::trim) {
        Ok(text) if text.starts_with("MANIFEST-") => {
            if db.join(text).is_file() {
                None
            } else {
                Some(format!("{}: CURRENT names {text}, which does not exist", db.display()))
            }
        }
        // Encrypted index: only presence can be checked.
        _ if has_any_manifest => None,
        _ => Some(format!("{}: no MANIFEST file", db.display())),
    }
}

pub fn health(data_dir: &Path, now: SystemTime) -> CacheHealth {
    let mut h = CacheHealth::default();
    for name in ["server-cache", "server-cache-cl2", "server-cache-priv", "server-cache-priv-cl2"] {
        let root = data_dir.join(name);
        if !root.is_dir() {
            continue;
        }
        if let Some(p) = check_leveldb(&root.join("db")) {
            h.problems.push(p);
        }
        if let Ok(rd) = fs::read_dir(&root) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if n.starts_with("cache_") && e.metadata().map(|m| m.is_file() && m.len() == 0).unwrap_or(false) {
                    h.problems.push(format!("{}: empty cache entry", e.path().display()));
                }
            }
        }
        if let Ok(rd) = fs::read_dir(root.join("unconfirmed")) {
            for e in rd.flatten() {
                let Ok(m) = e.metadata() else { continue };
                let old = m.modified().ok().and_then(|t| now.duration_since(t).ok()).is_some_and(|age| age > STALE_UNCONFIRMED);
                if m.is_file() && old {
                    h.stale_unconfirmed += 1;
                    h.stale_bytes += m.len();
                }
            }
        }
    }
    if let Ok(rd) = fs::read_dir(data_dir.join("cache").join("subprocess")) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_ascii_lowercase();
            if n.ends_with(".log") {
                continue;
            }
            if e.metadata().map(|m| m.is_file() && m.len() == 0).unwrap_or(false) {
                h.problems.push(format!("{}: empty executable", e.path().display()));
            }
        }
    }
    h
}

/// Builds a temp tree that mirrors the real layout (findings §1). Used by tests here and in `tests/`.
pub fn mirror_layout(data_dir: &Path) -> Vec<PathBuf> {
    let files: &[(&str, &[u8])] = &[
        ("cache/crashometry", b"gpu"),
        ("cache/launcher_skip_mtl2", b""),
        ("cache/executable_snapshot_1.bin", &[7u8; 4096]),
        ("cache/subprocess/FiveM_b3258_GTAProcess.exe", b"MZ.."),
        ("cache/subprocess/debug.log", b""),
        ("cache/servers/abc.json", b"{}"),
        ("server-cache/db/CURRENT", b"MANIFEST-000600\n"),
        ("server-cache/db/MANIFEST-000600", b"m"),
        ("server-cache/db/LOCK", b""),
        ("server-cache/db/000601.log", b""),
        ("server-cache-cl2/db/CURRENT", b"MANIFEST-000006\n"),
        ("server-cache-cl2/db/MANIFEST-000006", b"m"),
        ("server-cache-priv/db/CURRENT", &[0x9a, 0x01, 0xff, 0x10, 0x22]),
        ("server-cache-priv/db/MANIFEST-001023", b"enc"),
        ("server-cache-priv/cache_00069916d8d5b2a8b042e811cffa7a80b865fd0d", &[1u8; 8192]),
        ("server-cache-priv/unconfirmed/cache_09be6765", &[2u8; 20]),
        ("server-cache-priv-cl2/cache_029cf223dec83438df1c2a9324e2b9d580777d2c", &[3u8; 1024]),
        ("nui-storage/Default/Local Storage/leveldb/LOCK", b""),
        ("nui-storage/Default/Local Storage/leveldb/000003.log", b"ls"),
        ("nui-storage/GrShaderCache/data_0", &[4u8; 2048]),
        ("nui-storage-cl2/Default/Preferences", b"{}"),
        ("game-storage/game_files.dat", &[5u8; 1760]),
        ("game-storage/update+update.rpf_31cbd81373475d5407c20058733ea910cadce13b", &[6u8; 65536]),
        ("game-storage/ros_launcher_appdata_b576/login.dat", b"secret"),
    ];
    let mut out = Vec::new();
    for (rel, bytes) in files {
        let p = data_dir.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, bytes).unwrap();
        out.push(p);
    }
    fs::create_dir_all(data_dir.join("server-cache/unconfirmed")).unwrap();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use l911_core::fsutil::hash_file;
    use std::collections::BTreeMap;

    fn snapshot(dir: &Path) -> BTreeMap<String, String> {
        l911_core::fsutil::walk_files(dir)
            .unwrap()
            .into_iter()
            .map(|p| (p.strip_prefix(dir).unwrap().display().to_string(), hash_file(&p).unwrap().0))
            .collect()
    }

    #[test]
    fn light_clean_only_touches_light_folders_and_keeps_markers() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        mirror_layout(&data);
        let gs_before = snapshot(&data.join(PROTECTED));
        let priv_before = snapshot(&data.join("server-cache-priv"));
        let nui_before = snapshot(&data.join("nui-storage"));

        let before = info(&data, false);
        let r = clean(&data, CacheLevel::Light);
        assert!(r.failed.is_empty(), "{:?}", r.failed);
        assert_eq!(r.freed_bytes, before.light_bytes, "everything light except the zero-byte marker");
        assert!(data.join("cache/launcher_skip_mtl2").is_file());
        assert!(!data.join("cache/subprocess").exists());
        assert!(!data.join("server-cache/db").exists());
        assert!(data.join("cache").is_dir() && data.join("server-cache").is_dir(), "folders themselves stay");
        assert_eq!(snapshot(&data.join(PROTECTED)), gs_before);
        assert_eq!(snapshot(&data.join("server-cache-priv")), priv_before);
        assert_eq!(snapshot(&data.join("nui-storage")), nui_before);
    }

    #[test]
    fn full_clean_never_touches_game_storage() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        mirror_layout(&data);
        let gs_before = snapshot(&data.join(PROTECTED));
        let before = info(&data, false);
        let r = clean(&data, CacheLevel::Full);
        assert!(r.failed.is_empty(), "{:?}", r.failed);
        assert_eq!(r.freed_bytes, before.full_bytes);
        assert_eq!(snapshot(&data.join(PROTECTED)), gs_before, "game-storage byte-identical");
        let after = info(&data, false);
        assert_eq!(after.full_bytes, 0);
        assert_eq!(after.protected_bytes, before.protected_bytes);
    }

    #[cfg(windows)]
    #[test]
    fn junction_into_game_storage_is_removed_as_a_link_only() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        mirror_layout(&data);
        let gs = data.join(PROTECTED);
        let priv_size = |d: &Path| info(d, false).folders.iter().find(|f| f.name == "server-cache-priv").unwrap().bytes;
        let before_link = priv_size(&data);
        let link = data.join("server-cache-priv").join("evil");
        let out = std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(&link).arg(&gs).output().unwrap();
        assert!(out.status.success(), "mklink: {}", String::from_utf8_lossy(&out.stderr));
        let before = snapshot(&gs);
        assert_eq!(priv_size(&data), before_link, "measuring does not follow the junction");
        let r = clean(&data, CacheLevel::Full);
        assert!(r.failed.is_empty(), "{:?}", r.failed);
        assert!(!link.exists(), "the junction itself is gone");
        assert_eq!(snapshot(&gs), before, "its target is untouched");
    }

    #[test]
    fn protected_paths() {
        assert!(is_protected(Path::new(r"C:\x\FiveM.app\data\game-storage\a.rpf")));
        assert!(is_protected(Path::new(r"C:\x\FiveM.app\data\GAME-STORAGE")));
        assert!(!is_protected(Path::new(r"C:\x\FiveM.app\data\game-storage-old\a")));
        assert!(FOLDERS.iter().any(|(n, l)| *n == PROTECTED && l.is_none()));
        assert!(!included(None, CacheLevel::Full));
    }

    #[test]
    fn health_on_mirror_is_clean_then_detects_breakage() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        mirror_layout(&data);
        let h = health(&data, SystemTime::now());
        assert!(h.problems.is_empty(), "{:?}", h.problems);
        // Encrypted priv index passes; a CURRENT naming a missing manifest does not.
        fs::write(data.join("server-cache/db/CURRENT"), b"MANIFEST-999999\n").unwrap();
        fs::write(data.join("server-cache-priv/cache_ffff"), b"").unwrap();
        fs::write(data.join("cache/subprocess/FiveM_ROSService"), b"").unwrap();
        fs::remove_file(data.join("server-cache-cl2/db/CURRENT")).unwrap();
        let h = health(&data, SystemTime::now());
        assert_eq!(h.problems.len(), 4, "{:?}", h.problems);
        // Zero-byte files elsewhere (LevelDB LOCK, markers, NUI) are not corruption.
        assert!(h.problems.iter().all(|p| !p.contains("nui-storage") && !p.contains("launcher_skip")));
    }

    #[test]
    fn stale_unconfirmed_is_counted() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        mirror_layout(&data);
        let later = SystemTime::now() + Duration::from_secs(30 * 24 * 3600);
        let h = health(&data, later);
        assert_eq!(h.stale_unconfirmed, 1);
        assert_eq!(h.stale_bytes, 20);
    }
}
