//! Which folders the section shows, which it may write, and what the baseline covers.
//!
//! - `FiveM.app`: browsable. Writable except `data\`, `logs\`, `crashes\` (FiveM's own caches/logs).
//!   Baseline scope = everything except those three, `mods\`, `plugins\` and files FiveM rewrites
//!   on every launch (`CitizenFX.ini`, `cef_console.txt`, `desktop.ini`, `*.log`).
//! - `%APPDATA%\CitizenFX`: browsable and writable (user config: `gta5_settings.xml`, `fivem.cfg`…),
//!   outside the baseline (it changes on every launch).
//! - GTA V install folder(s): **read-only, always** (RPF browser reads them, nothing writes there).

use crate::error::{FilesError, Result};
use l911_core::FiveMPaths;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::{Component, Path, PathBuf};

/// Top-level folders of `FiveM.app` that are not part of the baseline.
pub const FIVEM_UNTRACKED_DIRS: &[&str] = &["data", "logs", "crashes", "mods", "plugins"];
/// Top-level folders of `FiveM.app` that the editor never writes.
pub const FIVEM_READONLY_DIRS: &[&str] = &["data", "logs", "crashes"];
/// Top-level folders of `CitizenFX` that are FiveM's own LevelDB stores (empty `LOCK`, churning
/// `.log`/`.ldb` files): not scanned, not watched, never treated as game files.
pub const CITIZENFX_STORE_DIRS: &[&str] = &["kvs", "kvs_cl2"];
/// Top-level files of `FiveM.app` that FiveM rewrites on every launch.
pub const FIVEM_VOLATILE_FILES: &[&str] = &["citizenfx.ini", "cef_console.txt", "desktop.ini"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RootKind {
    FivemApp,
    Citizenfx,
    Gta,
    GtaCl2,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct RootInfo {
    pub kind: RootKind,
    pub path: PathBuf,
    pub exists: bool,
    pub writable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Roots {
    pub fivem_app: PathBuf,
    pub citizenfx: PathBuf,
    pub gta: Option<PathBuf>,
    pub gta_cl2: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Write,
    ReadOnly,
}

impl Roots {
    pub fn from_paths(p: &FiveMPaths) -> Self {
        Roots {
            fivem_app: p.fivem_app.clone(),
            citizenfx: p.citizenfx_dir.clone(),
            gta: p.gta_path.clone(),
            gta_cl2: p.gta_path_cl2.clone().filter(|c| Some(c) != p.gta_path.as_ref()),
        }
    }

    pub fn list(&self) -> Vec<RootInfo> {
        let mut v = vec![
            RootInfo { kind: RootKind::FivemApp, exists: self.fivem_app.is_dir(), path: self.fivem_app.clone(), writable: true },
            RootInfo { kind: RootKind::Citizenfx, exists: self.citizenfx.is_dir(), path: self.citizenfx.clone(), writable: true },
        ];
        if let Some(g) = &self.gta {
            v.push(RootInfo { kind: RootKind::Gta, exists: g.is_dir(), path: g.clone(), writable: false });
        }
        // CitizenFX.ini usually has PathCL2 = IVPath (it does on the reference machine): list it once.
        if let Some(g) = self.gta_cl2.as_ref().filter(|c| self.gta.as_ref().is_none_or(|g| !g.as_os_str().eq_ignore_ascii_case(c.as_os_str()))) {
            v.push(RootInfo { kind: RootKind::GtaCl2, exists: g.is_dir(), path: g.clone(), writable: false });
        }
        v
    }

    /// Lexically cleans `raw` (absolute, no `..`). Errors for relative or escaping paths.
    pub fn normalize(raw: &Path) -> Result<PathBuf> {
        if !raw.is_absolute() {
            return Err(FilesError::OutsideRoots(raw.display().to_string()));
        }
        let mut out = PathBuf::new();
        for c in raw.components() {
            match c {
                Component::ParentDir => return Err(FilesError::OutsideRoots(raw.display().to_string())),
                Component::CurDir => {}
                other => out.push(other.as_os_str()),
            }
        }
        Ok(out)
    }

    fn is_gta(&self, p: &Path) -> bool {
        self.gta.as_deref().is_some_and(|g| starts_with_ci(p, g)) || self.gta_cl2.as_deref().is_some_and(|g| starts_with_ci(p, g))
    }

    /// What may be done with `path`. GTA folders win over everything (never writable).
    pub fn access(&self, path: &Path) -> Result<(PathBuf, Access)> {
        let p = Self::normalize(path)?;
        if self.is_gta(&p) {
            return Ok((p, Access::ReadOnly));
        }
        if let Some(rel) = rel_ci(&p, &self.fivem_app) {
            let first = rel.components().next().map(|c| c.as_os_str().to_string_lossy().to_lowercase());
            let ro = first.as_deref().is_some_and(|f| FIVEM_READONLY_DIRS.contains(&f));
            return Ok((p, if ro { Access::ReadOnly } else { Access::Write }));
        }
        if starts_with_ci(&p, &self.citizenfx) {
            return Ok((p, Access::Write));
        }
        Err(FilesError::OutsideRoots(path.display().to_string()))
    }

    pub fn check_read(&self, path: &Path) -> Result<PathBuf> {
        Ok(self.access(path)?.0)
    }

    pub fn check_write(&self, path: &Path) -> Result<PathBuf> {
        match self.access(path)? {
            (p, Access::Write) => Ok(p),
            (p, Access::ReadOnly) => Err(FilesError::ReadOnly(p.display().to_string())),
        }
    }

    /// Path relative to `FiveM.app` if `path` belongs to the baseline scope (`/` separated, lowercase-insensitive match).
    pub fn baseline_rel(&self, path: &Path) -> Option<String> {
        let rel = rel_ci(path, &self.fivem_app)?;
        let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
        if parts.is_empty() {
            return None;
        }
        let first = parts[0].to_lowercase();
        if parts.len() > 1 && FIVEM_UNTRACKED_DIRS.contains(&first.as_str()) {
            return None;
        }
        if parts.len() == 1 && (FIVEM_VOLATILE_FILES.contains(&first.as_str()) || FIVEM_UNTRACKED_DIRS.contains(&first.as_str())) {
            return None;
        }
        let last = parts.last().map(|s| s.to_lowercase()).unwrap_or_default();
        if last.ends_with(".log") || last.contains(".l911tmp-") {
            return None;
        }
        Some(parts.join("/"))
    }

    /// Is `dir` (inside FiveM.app) a directory whose contents belong to the baseline?
    pub fn dir_in_baseline_scope(&self, dir: &Path) -> bool {
        match rel_ci(dir, &self.fivem_app) {
            Some(rel) => match rel.components().next() {
                None => true,
                Some(c) => !FIVEM_UNTRACKED_DIRS.contains(&c.as_os_str().to_string_lossy().to_lowercase().as_str()),
            },
            None => false,
        }
    }

    /// Writes are watched/indexed below these.
    pub fn watch_roots(&self) -> Vec<PathBuf> {
        vec![self.fivem_app.clone(), self.citizenfx.clone()]
    }

    /// Events below these are ignored by the watcher (FiveM's caches and logs churn constantly).
    pub fn watch_ignored(&self, p: &Path) -> bool {
        if p.file_name().is_some_and(|n| n.to_string_lossy().contains(".l911tmp-")) {
            return true;
        }
        match rel_ci(p, &self.fivem_app) {
            Some(rel) => {
                let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect();
                match parts.as_slice() {
                    [first, _, ..] => FIVEM_READONLY_DIRS.contains(&first.as_str()),
                    [only] => FIVEM_READONLY_DIRS.contains(&only.as_str()) || only == "cef_console.txt" || only == "desktop.ini",
                    [] => true,
                }
            }
            None => rel_ci(p, &self.citizenfx).is_some_and(|rel| {
                rel.components().next().is_some_and(|c| CITIZENFX_STORE_DIRS.contains(&c.as_os_str().to_string_lossy().to_lowercase().as_str()))
            }),
        }
    }
}

/// Case-insensitive `starts_with` on whole components (Windows semantics).
pub fn starts_with_ci(p: &Path, root: &Path) -> bool {
    rel_ci(p, root).is_some()
}

/// `p` relative to `root`, comparing components case-insensitively.
pub fn rel_ci(p: &Path, root: &Path) -> Option<PathBuf> {
    let mut pc = p.components();
    for rc in root.components() {
        let a = pc.next()?;
        if !a.as_os_str().to_string_lossy().eq_ignore_ascii_case(&rc.as_os_str().to_string_lossy()) {
            return None;
        }
    }
    Some(pc.as_path().to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roots() -> Roots {
        Roots {
            fivem_app: PathBuf::from(r"C:\L\FiveM\FiveM.app"),
            citizenfx: PathBuf::from(r"C:\R\CitizenFX"),
            gta: Some(PathBuf::from(r"C:\Games\GTA")),
            gta_cl2: None,
        }
    }

    #[test]
    fn access_rules() {
        let r = roots();
        assert!(r.check_write(Path::new(r"C:\L\FiveM\FiveM.app\citizen\common\data\x.dat")).is_ok());
        assert!(r.check_write(Path::new(r"c:\l\fivem\fivem.app\MODS\update.rpf")).is_ok());
        assert!(matches!(r.check_write(Path::new(r"C:\L\FiveM\FiveM.app\data\cache\x")), Err(FilesError::ReadOnly(_))));
        assert!(matches!(r.check_write(Path::new(r"C:\Games\GTA\update\update.rpf")), Err(FilesError::ReadOnly(_))));
        assert!(r.check_read(Path::new(r"C:\Games\GTA\update\update.rpf")).is_ok());
        assert!(r.check_write(Path::new(r"C:\R\CitizenFX\gta5_settings.xml")).is_ok());
        assert!(matches!(r.check_read(Path::new(r"C:\Windows\win.ini")), Err(FilesError::OutsideRoots(_))));
        assert!(matches!(
            r.check_write(Path::new(r"C:\L\FiveM\FiveM.app\citizen\..\..\..\x")),
            Err(FilesError::OutsideRoots(_))
        ));
        assert!(r.check_read(Path::new("relative.txt")).is_err());
    }

    #[test]
    fn cl2_listed_once_when_it_is_the_same_folder() {
        let mut r = roots();
        r.gta_cl2 = Some(PathBuf::from(r"c:\games\gta"));
        assert_eq!(r.list().len(), 3);
        r.gta_cl2 = Some(PathBuf::from(r"D:\GTA CL2"));
        assert_eq!(r.list().iter().filter(|x| x.kind == RootKind::GtaCl2).count(), 1);
    }

    #[test]
    fn baseline_scope() {
        let r = roots();
        let app = Path::new(r"C:\L\FiveM\FiveM.app");
        assert_eq!(r.baseline_rel(&app.join(r"citizen\version.txt")).as_deref(), Some("citizen/version.txt"));
        assert_eq!(r.baseline_rel(&app.join("adhesive.dll")).as_deref(), Some("adhesive.dll"));
        assert_eq!(r.baseline_rel(&app.join("CitizenFX.ini")), None);
        assert_eq!(r.baseline_rel(&app.join(r"data\cache\x")), None);
        assert_eq!(r.baseline_rel(&app.join(r"mods\update.rpf")), None);
        assert_eq!(r.baseline_rel(&app.join(r"citizen\x.log")), None);
        assert_eq!(r.baseline_rel(Path::new(r"C:\R\CitizenFX\fivem.cfg")), None);
        assert!(r.dir_in_baseline_scope(&app.join("citizen")));
        assert!(!r.dir_in_baseline_scope(&app.join("mods")));
    }

    #[test]
    fn watcher_ignores_caches() {
        let r = roots();
        let app = Path::new(r"C:\L\FiveM\FiveM.app");
        assert!(r.watch_ignored(&app.join(r"data\game-storage\x")));
        assert!(r.watch_ignored(&app.join(r"logs\a.log")));
        assert!(r.watch_ignored(&r.citizenfx.join(r"KVS\000533.log")));
        assert!(!r.watch_ignored(&r.citizenfx.join("gta5_settings.xml")));
        assert!(r.watch_ignored(&app.join(r"citizen\.x.dat.l911tmp-abc")));
        assert!(!r.watch_ignored(&app.join(r"citizen\common\data\visualsettings.dat")));
        assert!(!r.watch_ignored(&app.join(r"mods\update.rpf")));
    }
}
