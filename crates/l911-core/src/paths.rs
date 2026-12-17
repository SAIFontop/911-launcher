//! Path discovery (SYSTEM.md 1.2) and the launcher's own data directories (PLAN.md 4).
//!
//! Verified layout (docs/findings/core.md §1):
//! - `FiveM.app` = `%LOCALAPPDATA%\FiveM\FiveM.app`; the launcher `FiveM.exe` is its **parent's** child.
//! - `CitizenFX.ini` is inside `FiveM.app`; `[Game]` holds `IVPath`, `PathCL2`, `UpdateChannel`,
//!   `DefaultBuild`, `SavedBuildNumber`, `PureLevel`.
//! - Supported builds = `FiveM.app\CitizenFX_SubProcess_game_<build>_aslr.bin` (builds < 1000 are stubs).
//! - Registry fallback: `HKCU\Software\Classes\fivem\shell\open\command`, then
//!   `HKCU\Software\Classes\FiveM.ProtocolHandler\shell\open\command`, then the Uninstall entry
//!   whose `DisplayName` is `FiveM` (`InstallLocation`).
//!
//! [`FiveMPaths::from_roots`] uses only two roots (LOCALAPPDATA, APPDATA) so tests can run on a temp dir.

use crate::error::{CoreError, Result};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// The launcher's own storage, `%LOCALAPPDATA%\911Launcher\` by default.
#[derive(Debug, Clone, Serialize, Type)]
pub struct AppDirs {
    pub root: PathBuf,
    pub settings: PathBuf,
    pub db: PathBuf,
    pub backups: PathBuf,
    pub logs: PathBuf,
    pub cache: PathBuf,
    /// Small state files owned by core (journal, FiveM fingerprint).
    pub state: PathBuf,
}

impl AppDirs {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        AppDirs {
            settings: root.join("settings"),
            db: root.join("db"),
            backups: root.join("backups"),
            logs: root.join("logs"),
            cache: root.join("cache"),
            state: root.join("state"),
            root,
        }
    }

    /// `%LOCALAPPDATA%\911Launcher`.
    pub fn default_root() -> Option<PathBuf> {
        std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("911Launcher"))
    }

    pub fn ensure(&self) -> Result<()> {
        for d in [&self.root, &self.settings, &self.db, &self.backups, &self.logs, &self.cache, &self.state] {
            fs::create_dir_all(d).map_err(CoreError::io(d))?;
        }
        Ok(())
    }

    pub fn journal_file(&self) -> PathBuf {
        self.state.join("journal.json")
    }

    /// SQLite file of a section: `db/<section>.db`.
    pub fn db_file(&self, section: &str) -> PathBuf {
        self.db.join(format!("{section}.db"))
    }
}

/// The two roots everything is derived from.
#[derive(Debug, Clone)]
pub struct PathRoots {
    /// `%LOCALAPPDATA%`
    pub local_appdata: PathBuf,
    /// `%APPDATA%`
    pub appdata: PathBuf,
}

impl PathRoots {
    pub fn from_env() -> Option<Self> {
        Some(PathRoots {
            local_appdata: std::env::var_os("LOCALAPPDATA")?.into(),
            appdata: std::env::var_os("APPDATA")?.into(),
        })
    }
}

/// Manual overrides from the app settings ("the user can edit any path").
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct PathOverrides {
    pub fivem_app: Option<PathBuf>,
    pub citizenfx_dir: Option<PathBuf>,
    pub gta_path: Option<PathBuf>,
    pub gta_path_cl2: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PathSource {
    Default,
    Registry,
    Override,
}

/// Everything core knows about the FiveM install. Paths are absolute.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct FiveMPaths {
    /// `...\FiveM\FiveM.app`
    pub fivem_app: PathBuf,
    pub fivem_app_source: PathSource,
    /// `...\FiveM\FiveM.exe` (parent of `FiveM.app`).
    pub fivem_exe: PathBuf,
    pub fivem_exe_exists: bool,
    /// `%APPDATA%\CitizenFX`
    pub citizenfx_dir: PathBuf,
    /// `FiveM.app\CitizenFX.ini`
    pub citizenfx_ini: PathBuf,
    /// `[Game] IVPath`, or the override.
    pub gta_path: Option<PathBuf>,
    /// `GTA5.exe` and `x64a.rpf` both exist in `gta_path`.
    pub gta_path_valid: bool,
    /// `[Game] PathCL2`, or the override.
    pub gta_path_cl2: Option<PathBuf>,
    pub gta_path_cl2_valid: bool,
    /// Builds the installed FiveM supports (from the `.bin` files), ascending.
    pub builds: Vec<u32>,
    /// `[Game] DefaultBuild`
    pub default_build: Option<u32>,
    /// `[Game] UpdateChannel` (e.g. `production`, `beta`, `canary`).
    pub update_channel: Option<String>,
    /// `[Game] PureLevel` (client side).
    pub pure_level: Option<u8>,
}

impl FiveMPaths {
    /// Builds the paths from the two roots and the overrides. No registry access.
    pub fn from_roots(roots: &PathRoots, overrides: &PathOverrides) -> Result<FiveMPaths> {
        let (fivem_app, source) = match &overrides.fivem_app {
            Some(p) => (p.clone(), PathSource::Override),
            None => (roots.local_appdata.join("FiveM").join("FiveM.app"), PathSource::Default),
        };
        let citizenfx_dir = overrides.citizenfx_dir.clone().unwrap_or_else(|| roots.appdata.join("CitizenFX"));
        Self::build(fivem_app, source, citizenfx_dir, overrides)
    }

    /// Real discovery: default location, then registry fallback (Windows).
    pub fn discover(overrides: &PathOverrides) -> Result<FiveMPaths> {
        let roots = PathRoots::from_env()
            .ok_or_else(|| CoreError::FiveMNotFound("LOCALAPPDATA/APPDATA not set".into()))?;
        match Self::from_roots(&roots, overrides) {
            Ok(p) => Ok(p),
            Err(first) if overrides.fivem_app.is_none() => {
                let Some(dir) = registry::fivem_install_dir() else {
                    return Err(first);
                };
                let citizenfx_dir = overrides.citizenfx_dir.clone().unwrap_or_else(|| roots.appdata.join("CitizenFX"));
                Self::build(dir.join("FiveM.app"), PathSource::Registry, citizenfx_dir, overrides)
            }
            Err(e) => Err(e),
        }
    }

    fn build(fivem_app: PathBuf, source: PathSource, citizenfx_dir: PathBuf, ov: &PathOverrides) -> Result<FiveMPaths> {
        if !fivem_app.is_dir() {
            return Err(CoreError::FiveMNotFound(format!("{} does not exist", fivem_app.display())));
        }
        let fivem_exe = fivem_app.parent().map(|p| p.join("FiveM.exe")).unwrap_or_else(|| fivem_app.join("FiveM.exe"));
        let citizenfx_ini = fivem_app.join("CitizenFX.ini");
        let ini = fs::read_to_string(&citizenfx_ini).map(|t| Ini::parse(&t)).unwrap_or_default();

        let gta_path = ov.gta_path.clone().or_else(|| ini.get("Game", "IVPath").map(PathBuf::from));
        let gta_path_cl2 = ov.gta_path_cl2.clone().or_else(|| ini.get("Game", "PathCL2").map(PathBuf::from));
        Ok(FiveMPaths {
            fivem_exe_exists: fivem_exe.is_file(),
            gta_path_valid: gta_path.as_deref().is_some_and(is_valid_gta_dir),
            gta_path_cl2_valid: gta_path_cl2.as_deref().is_some_and(is_valid_gta_dir),
            builds: installed_builds(&fivem_app),
            default_build: ini.get("Game", "DefaultBuild").and_then(|v| v.parse().ok()),
            update_channel: ini.get("Game", "UpdateChannel").map(str::to_string),
            pure_level: ini.get("Game", "PureLevel").and_then(|v| v.parse().ok()),
            fivem_app,
            fivem_app_source: source,
            fivem_exe,
            citizenfx_dir,
            citizenfx_ini,
            gta_path,
            gta_path_cl2,
        })
    }

    pub fn citizen_dir(&self) -> PathBuf {
        self.fivem_app.join("citizen")
    }
    pub fn data_dir(&self) -> PathBuf {
        self.fivem_app.join("data")
    }
    pub fn logs_dir(&self) -> PathBuf {
        self.fivem_app.join("logs")
    }
    pub fn crashes_dir(&self) -> PathBuf {
        self.fivem_app.join("crashes")
    }
    pub fn mods_dir(&self) -> PathBuf {
        self.fivem_app.join("mods")
    }
    pub fn plugins_dir(&self) -> PathBuf {
        self.fivem_app.join("plugins")
    }
    /// `true` if `path` lies inside a FiveM-owned tree (FiveM.app, CitizenFX, or the GTA dirs).
    pub fn is_fivem_path(&self, path: &Path) -> bool {
        let mut roots = vec![self.fivem_app.clone(), self.citizenfx_dir.clone()];
        roots.extend(self.gta_path.clone());
        roots.extend(self.gta_path_cl2.clone());
        roots.iter().any(|r| path.starts_with(r))
    }
}

pub fn is_valid_gta_dir(dir: &Path) -> bool {
    dir.join("GTA5.exe").is_file() && dir.join("x64a.rpf").is_file()
}

/// Parses `CitizenFX_SubProcess_game_<build>_aslr.bin` names. Builds below 1000 are stubs.
pub fn parse_build_file_name(name: &str) -> Option<u32> {
    let rest = name.strip_prefix("CitizenFX_SubProcess_game_")?.strip_suffix("_aslr.bin")?;
    let b: u32 = rest.parse().ok()?;
    (b >= 1000).then_some(b)
}

pub fn installed_builds(fivem_app: &Path) -> Vec<u32> {
    let mut v: Vec<u32> = fs::read_dir(fivem_app)
        .map(|rd| rd.flatten().filter_map(|e| parse_build_file_name(&e.file_name().to_string_lossy())).collect())
        .unwrap_or_default();
    v.sort_unstable();
    v.dedup();
    v
}

/// Extracts the executable from a shell command such as `"C:\x\FiveM.exe" "%1"`.
pub fn parse_command_exe(cmd: &str) -> Option<PathBuf> {
    let cmd = cmd.trim();
    let exe = if let Some(rest) = cmd.strip_prefix('"') {
        rest.split('"').next()?
    } else {
        cmd.split_whitespace().next()?
    };
    (!exe.is_empty()).then(|| PathBuf::from(exe))
}

/// Minimal INI reader (sections + `key=value`; `;`/`#` comments). Keys are case-insensitive.
#[derive(Debug, Default, Clone)]
pub struct Ini {
    map: BTreeMap<(String, String), String>,
}

impl Ini {
    pub fn parse(text: &str) -> Ini {
        let mut map = BTreeMap::new();
        let mut section = String::new();
        for raw in text.lines() {
            let line = raw.trim().trim_start_matches('\u{feff}');
            if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
                continue;
            }
            if let Some(s) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                section = s.trim().to_ascii_lowercase();
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                map.insert((section.clone(), k.trim().to_ascii_lowercase()), v.trim().to_string());
            }
        }
        Ini { map }
    }

    pub fn get(&self, section: &str, key: &str) -> Option<&str> {
        self.map
            .get(&(section.to_ascii_lowercase(), key.to_ascii_lowercase()))
            .map(String::as_str)
            .filter(|v| !v.is_empty())
    }
}

#[cfg(windows)]
mod registry {
    use super::parse_command_exe;
    use std::path::PathBuf;
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY, HKEY_CURRENT_USER, RRF_RT_REG_SZ};

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Reads a REG_SZ value (`None` name = default value) from HKCU.
    pub(super) fn read_sz(root: HKEY, subkey: &str, value: Option<&str>) -> Option<String> {
        let sk = wide(subkey);
        let vn = value.map(wide);
        let vptr = vn.as_ref().map(|v| v.as_ptr()).unwrap_or(std::ptr::null());
        let mut len: u32 = 0;
        // SAFETY: size query then read into a buffer of the reported size.
        unsafe {
            if RegGetValueW(root, sk.as_ptr(), vptr, RRF_RT_REG_SZ, std::ptr::null_mut(), std::ptr::null_mut(), &mut len) != 0 {
                return None;
            }
            let mut buf = vec![0u16; (len as usize / 2) + 1];
            let mut len2 = (buf.len() * 2) as u32;
            if RegGetValueW(root, sk.as_ptr(), vptr, RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut len2) != 0 {
                return None;
            }
            let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            Some(String::from_utf16_lossy(&buf[..n]))
        }
    }

    fn subkeys(root: HKEY, path: &str) -> Vec<String> {
        use windows_sys::Win32::System::Registry::{RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, KEY_READ};
        let p = wide(path);
        let mut out = Vec::new();
        // SAFETY: standard open/enumerate/close sequence.
        unsafe {
            let mut h: HKEY = std::ptr::null_mut();
            if RegOpenKeyExW(root, p.as_ptr(), 0, KEY_READ, &mut h) != 0 {
                return out;
            }
            let mut i = 0;
            loop {
                let mut name = [0u16; 256];
                let mut n = name.len() as u32;
                let r = RegEnumKeyExW(h, i, name.as_mut_ptr(), &mut n, std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
                if r != 0 {
                    break;
                }
                out.push(String::from_utf16_lossy(&name[..n as usize]));
                i += 1;
            }
            RegCloseKey(h);
        }
        out
    }

    /// Directory that contains `FiveM.exe` (and `FiveM.app`), from the registry.
    pub fn fivem_install_dir() -> Option<PathBuf> {
        for key in [
            r"Software\Classes\fivem\shell\open\command",
            r"Software\Classes\FiveM.ProtocolHandler\shell\open\command",
        ] {
            if let Some(exe) = read_sz(HKEY_CURRENT_USER, key, None).as_deref().and_then(parse_command_exe) {
                if let Some(dir) = exe.parent() {
                    if dir.join("FiveM.app").is_dir() {
                        return Some(dir.to_path_buf());
                    }
                }
            }
        }
        let base = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
        for sk in subkeys(HKEY_CURRENT_USER, base) {
            let k = format!(r"{base}\{sk}");
            if read_sz(HKEY_CURRENT_USER, &k, Some("DisplayName")).as_deref() == Some("FiveM") {
                if let Some(loc) = read_sz(HKEY_CURRENT_USER, &k, Some("InstallLocation")) {
                    let dir = PathBuf::from(loc);
                    if dir.join("FiveM.app").is_dir() {
                        return Some(dir);
                    }
                }
            }
        }
        None
    }
}

#[cfg(not(windows))]
mod registry {
    pub fn fivem_install_dir() -> Option<std::path::PathBuf> {
        None
    }
}

#[cfg(test)]
pub(crate) use tests::fake_install;

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a fake install mirroring the real layout in docs/findings/core.md.
    pub(crate) fn fake_install(root: &Path) -> PathRoots {
        let local = root.join("Local");
        let roaming = root.join("Roaming");
        let app = local.join("FiveM").join("FiveM.app");
        let gta = root.join("GTA V");
        fs::create_dir_all(app.join("citizen")).unwrap();
        fs::create_dir_all(roaming.join("CitizenFX")).unwrap();
        fs::create_dir_all(&gta).unwrap();
        fs::write(local.join("FiveM").join("FiveM.exe"), b"exe").unwrap();
        fs::write(gta.join("GTA5.exe"), b"x").unwrap();
        fs::write(gta.join("x64a.rpf"), b"x").unwrap();
        for b in ["1", "1604", "3258", "3407", "mtl"] {
            fs::write(app.join(format!("CitizenFX_SubProcess_game_{b}_aslr.bin")), b"b").unwrap();
        }
        fs::write(app.join("CitizenFX_SubProcess_chrome.bin"), b"c").unwrap();
        fs::write(
            app.join("CitizenFX.ini"),
            format!(
                "[Game]\r\nIVPath={}\r\nDefaultBuild=3258\r\nSavedBuildNumber=3889\r\nUpdateChannel=beta\r\nPureLevel=0\r\nPathCL2={}\\missing\r\n",
                gta.display(),
                root.display()
            ),
        )
        .unwrap();
        PathRoots { local_appdata: local, appdata: roaming }
    }

    #[test]
    fn discovers_layout_from_two_roots() {
        let d = tempfile::tempdir().unwrap();
        let roots = fake_install(d.path());
        let p = FiveMPaths::from_roots(&roots, &PathOverrides::default()).unwrap();
        assert_eq!(p.fivem_app_source, PathSource::Default);
        assert!(p.fivem_exe_exists);
        assert_eq!(p.fivem_exe, roots.local_appdata.join("FiveM").join("FiveM.exe"));
        assert_eq!(p.citizenfx_ini, p.fivem_app.join("CitizenFX.ini"));
        assert!(p.gta_path_valid);
        assert!(!p.gta_path_cl2_valid);
        assert_eq!(p.builds, vec![1604, 3258, 3407]);
        assert_eq!(p.default_build, Some(3258));
        assert_eq!(p.update_channel.as_deref(), Some("beta"));
        assert_eq!(p.pure_level, Some(0));
        assert!(p.is_fivem_path(&p.citizen_dir().join("x")));
    }

    #[test]
    fn missing_install_is_an_error_and_override_wins() {
        let d = tempfile::tempdir().unwrap();
        let roots = PathRoots { local_appdata: d.path().join("L"), appdata: d.path().join("R") };
        let e = FiveMPaths::from_roots(&roots, &PathOverrides::default()).unwrap_err();
        assert_eq!(e.code(), "core.fivem_not_found");

        let real = fake_install(&d.path().join("elsewhere"));
        let ov = PathOverrides {
            fivem_app: Some(real.local_appdata.join("FiveM").join("FiveM.app")),
            ..Default::default()
        };
        let p = FiveMPaths::from_roots(&roots, &ov).unwrap();
        assert_eq!(p.fivem_app_source, PathSource::Override);
        assert_eq!(p.builds.len(), 3);
    }

    #[test]
    fn command_parsing() {
        assert_eq!(
            parse_command_exe(r#""C:\Users\u\AppData\Local\FiveM\FiveM.exe" "%1""#),
            Some(PathBuf::from(r"C:\Users\u\AppData\Local\FiveM\FiveM.exe"))
        );
        assert_eq!(parse_command_exe(r"C:\F\FiveM.exe %1"), Some(PathBuf::from(r"C:\F\FiveM.exe")));
        assert_eq!(parse_command_exe("   "), None);
    }

    #[test]
    fn build_names() {
        assert_eq!(parse_build_file_name("CitizenFX_SubProcess_game_3258_aslr.bin"), Some(3258));
        assert_eq!(parse_build_file_name("CitizenFX_SubProcess_game_1_aslr.bin"), None);
        assert_eq!(parse_build_file_name("CitizenFX_SubProcess_game_mtl.bin"), None);
        assert_eq!(parse_build_file_name("CitizenFX_SubProcess_chrome.bin"), None);
    }

    #[test]
    fn ini_is_case_insensitive_and_ignores_comments() {
        let ini = Ini::parse("\u{feff}; c\n[game]\nivpath = C:\\G \nEmpty=\n");
        assert_eq!(ini.get("Game", "IVPath"), Some("C:\\G"));
        assert_eq!(ini.get("Game", "Empty"), None);
    }
}
