//! Operating-system access the tweaks need, behind traits so every tweak can be tested on fakes.
//! - [`SystemApi`]: unelevated reads/writes (power scheme reads, HKCU values, HAGS, processes);
//! - [`AdminApi`]: the elevated helper (`core.helper`), SYSTEM.md 1.11.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use l911_core::helper::PriorityLevel;
use l911_core::Core;

use crate::error::{PerfError, PerfResult};

pub const SCHEME_BALANCED: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";
pub const SCHEME_HIGH: &str = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";
pub const SCHEME_ULTIMATE: &str = "e9a42b02-d5df-448d-aa00-03f14749eb61";
/// Power mode overlay "Best performance" (Windows 10/11 power slider).
pub const OVERLAY_BEST_PERFORMANCE: &str = "ded574b5-45a0-4f42-8737-46345c09c238";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcEntry {
    pub pid: u32,
    pub name: String,
    pub exe: Option<PathBuf>,
}

pub trait SystemApi: Send + Sync {
    fn active_power_scheme(&self) -> Option<String>;
    /// Active AC power-mode overlay GUID, if any.
    fn power_overlay(&self) -> Option<String>;
    fn power_scheme_exists(&self, guid: &str) -> bool;
    /// HKCU DWORD (`None` = value absent).
    fn reg_get_dword(&self, path: &str, name: &str) -> PerfResult<Option<u32>>;
    /// Writes (or with `None` deletes) an HKCU DWORD.
    fn reg_set_dword(&self, path: &str, name: &str, value: Option<u32>) -> PerfResult<()>;
    /// Hardware-accelerated GPU scheduling (`HwSchMode == 2`).
    fn hags_enabled(&self) -> Option<bool>;
    fn processes(&self) -> Vec<ProcEntry>;
    fn is_alive(&self, pid: u32) -> bool;
    /// Asks a process to close (WM_CLOSE to its windows). Never kills.
    fn close_process(&self, pid: u32) -> PerfResult<()>;
    fn start_process(&self, exe: &Path) -> PerfResult<()>;
    /// Image name of a process.
    fn process_name(&self, pid: u32) -> Option<String> {
        self.processes().into_iter().find(|p| p.pid == pid).map(|p| p.name)
    }
}

#[l911_core::async_trait]
pub trait AdminApi: Send + Sync {
    async fn set_power_plan(&self, guid: &str) -> PerfResult<String>;
    async fn restore_power_plan(&self, guid: Option<&str>) -> PerfResult<()>;
    async fn purge_standby_list(&self) -> PerfResult<()>;
    async fn set_process_priority(&self, pid: u32, level: PriorityLevel) -> PerfResult<()>;
}

/// The real helper through core.
pub struct CoreAdmin(pub Arc<Core>);

#[l911_core::async_trait]
impl AdminApi for CoreAdmin {
    async fn set_power_plan(&self, guid: &str) -> PerfResult<String> {
        Ok(self.0.helper.set_power_plan(guid).await?)
    }
    async fn restore_power_plan(&self, guid: Option<&str>) -> PerfResult<()> {
        Ok(self.0.helper.restore_power_plan(guid).await?)
    }
    async fn purge_standby_list(&self) -> PerfResult<()> {
        Ok(self.0.helper.purge_standby_list().await?)
    }
    async fn set_process_priority(&self, pid: u32, level: PriorityLevel) -> PerfResult<()> {
        Ok(self.0.helper.set_process_priority(pid, level).await?)
    }
}

/// Processes `proc.close_apps` refuses to touch: Windows, the game, its launchers and ourselves.
pub fn close_denied(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    const EXACT: &[&str] = &[
        "system", "registry", "smss.exe", "csrss.exe", "wininit.exe", "winlogon.exe", "services.exe", "lsass.exe",
        "svchost.exe", "dwm.exe", "explorer.exe", "fontdrvhost.exe", "sihost.exe", "ctfmon.exe", "taskhostw.exe",
        "runtimebroker.exe", "searchhost.exe", "startmenuexperiencehost.exe", "shellexperiencehost.exe",
        "audiodg.exe", "conhost.exe", "launcher-911.exe", "l911-helper.exe", "msedgewebview2.exe",
    ];
    const PREFIX: &[&str] = &["fivem", "gta", "rockstar", "socialclub", "steam", "epicgames", "nvidia", "nv"];
    EXACT.contains(&n.as_str()) || PREFIX.iter().any(|p| n.starts_with(p))
}

// ---------------------------------------------------------------- real (Windows)

pub struct RealSystem;

#[cfg(windows)]
mod win {
    use super::*;
    use windows_sys::core::GUID;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LocalFree};
    use windows_sys::Win32::System::Power::{PowerGetActiveScheme, PowerReadFriendlyName};
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, PostMessageW, WM_CLOSE};
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE};
    use winreg::RegKey;

    pub fn guid_to_string(g: &GUID) -> String {
        let d = g.data4;
        format!(
            "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
            g.data1, g.data2, g.data3, d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]
        )
    }

    pub fn parse_guid(s: &str) -> Option<GUID> {
        let n = l911_helper::normalize_guid(s)?;
        u128::from_str_radix(&n.replace('-', ""), 16).ok().map(GUID::from_u128)
    }

    impl SystemApi for RealSystem {
        fn active_power_scheme(&self) -> Option<String> {
            let mut p: *mut GUID = std::ptr::null_mut();
            // SAFETY: out-pointer; the buffer is freed with LocalFree.
            unsafe {
                if PowerGetActiveScheme(std::ptr::null_mut(), &mut p) != 0 || p.is_null() {
                    return None;
                }
                let g = *p;
                LocalFree(p as *mut std::ffi::c_void);
                Some(guid_to_string(&g))
            }
        }

        fn power_overlay(&self) -> Option<String> {
            let k = RegKey::predef(HKEY_LOCAL_MACHINE)
                .open_subkey_with_flags(r"SYSTEM\CurrentControlSet\Control\Power\User\PowerSchemes", KEY_READ)
                .ok()?;
            let v: String = k.get_value("ActiveOverlayAcPowerScheme").ok()?;
            l911_helper::normalize_guid(&v)
        }

        fn power_scheme_exists(&self, guid: &str) -> bool {
            let Some(g) = parse_guid(guid) else { return false };
            let mut size = 0u32;
            // SAFETY: size query (null buffer) on a GUID local.
            let r = unsafe {
                PowerReadFriendlyName(std::ptr::null_mut(), &g, std::ptr::null(), std::ptr::null(), std::ptr::null_mut(), &mut size)
            };
            r == 0 && size > 0
        }

        fn reg_get_dword(&self, path: &str, name: &str) -> PerfResult<Option<u32>> {
            let key = match RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(path, KEY_READ) {
                Ok(k) => k,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(e) => return Err(PerfError::System(format!("open HKCU\\{path}: {e}"))),
            };
            match key.get_value::<u32, _>(name) {
                Ok(v) => Ok(Some(v)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(PerfError::System(format!("read {name}: {e}"))),
            }
        }

        fn reg_set_dword(&self, path: &str, name: &str, value: Option<u32>) -> PerfResult<()> {
            let err = |e: std::io::Error| PerfError::System(format!("HKCU\\{path}\\{name}: {e}"));
            match value {
                Some(v) => {
                    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(path).map_err(err)?;
                    key.set_value(name, &v).map_err(err)
                }
                None => match RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(path, KEY_SET_VALUE) {
                    Ok(key) => match key.delete_value(name) {
                        Ok(()) => Ok(()),
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                        Err(e) => Err(err(e)),
                    },
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                    Err(e) => Err(err(e)),
                },
            }
        }

        fn hags_enabled(&self) -> Option<bool> {
            let k = RegKey::predef(HKEY_LOCAL_MACHINE)
                .open_subkey_with_flags(r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers", KEY_READ)
                .ok()?;
            let v: u32 = k.get_value("HwSchMode").ok()?;
            Some(v == 2)
        }

        fn processes(&self) -> Vec<ProcEntry> {
            let mut sys = sysinfo::System::new();
            sys.refresh_processes_specifics(
                sysinfo::ProcessesToUpdate::All,
                true,
                sysinfo::ProcessRefreshKind::nothing().with_exe(sysinfo::UpdateKind::OnlyIfNotSet),
            );
            sys.processes()
                .values()
                .map(|p| ProcEntry {
                    pid: p.pid().as_u32(),
                    name: p.name().to_string_lossy().into_owned(),
                    exe: p.exe().map(Path::to_path_buf),
                })
                .collect()
        }

        fn is_alive(&self, pid: u32) -> bool {
            let mut sys = sysinfo::System::new();
            let pid = sysinfo::Pid::from_u32(pid);
            sys.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[pid]), true);
            sys.process(pid).is_some()
        }

        fn close_process(&self, pid: u32) -> PerfResult<()> {
            struct Ctx {
                pid: u32,
                posted: u32,
            }
            unsafe extern "system" fn each(hwnd: HWND, lp: LPARAM) -> i32 {
                // SAFETY: lp is the &mut Ctx passed below, alive for the EnumWindows call.
                let ctx = unsafe { &mut *(lp as *mut Ctx) };
                let mut owner = 0u32;
                // SAFETY: plain query on a window handle given by EnumWindows.
                unsafe { GetWindowThreadProcessId(hwnd, &mut owner) };
                if owner == ctx.pid {
                    // SAFETY: posting a message never blocks on the target.
                    if unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) } != 0 {
                        ctx.posted += 1;
                    }
                }
                1
            }
            let mut ctx = Ctx { pid, posted: 0 };
            // SAFETY: callback only touches ctx during the call.
            unsafe { EnumWindows(Some(each), &mut ctx as *mut Ctx as LPARAM) };
            if ctx.posted == 0 {
                return Err(PerfError::System(format!("process {pid} has no window to close")));
            }
            Ok(())
        }

        fn start_process(&self, exe: &Path) -> PerfResult<()> {
            std::process::Command::new(exe)
                .spawn()
                .map(|_| ())
                .map_err(|e| PerfError::System(format!("start {}: {e}", exe.display())))
        }
    }
}

#[cfg(not(windows))]
impl SystemApi for RealSystem {
    fn active_power_scheme(&self) -> Option<String> {
        None
    }
    fn power_overlay(&self) -> Option<String> {
        None
    }
    fn power_scheme_exists(&self, _: &str) -> bool {
        false
    }
    fn reg_get_dword(&self, _: &str, _: &str) -> PerfResult<Option<u32>> {
        Ok(None)
    }
    fn reg_set_dword(&self, _: &str, _: &str, _: Option<u32>) -> PerfResult<()> {
        Err(PerfError::Unavailable("Windows only".into()))
    }
    fn hags_enabled(&self) -> Option<bool> {
        None
    }
    fn processes(&self) -> Vec<ProcEntry> {
        Vec::new()
    }
    fn is_alive(&self, _: u32) -> bool {
        false
    }
    fn close_process(&self, _: u32) -> PerfResult<()> {
        Err(PerfError::Unavailable("Windows only".into()))
    }
    fn start_process(&self, _: &Path) -> PerfResult<()> {
        Err(PerfError::Unavailable("Windows only".into()))
    }
}

// ---------------------------------------------------------------- fakes (tests, mock UI data)

/// In-memory machine: power state, HKCU values, processes. Shared with [`FakeAdmin`].
#[derive(Debug, Default)]
pub struct FakeMachine {
    pub active_scheme: String,
    pub overlay: Option<String>,
    pub schemes: Vec<String>,
    pub registry: HashMap<(String, String), u32>,
    pub hags: Option<bool>,
    pub procs: Vec<ProcEntry>,
    pub priorities: HashMap<u32, PriorityLevel>,
    pub purges: u32,
    pub started: Vec<PathBuf>,
    /// Commands of the admin side fail with `denied` (helper refused / UAC declined).
    pub admin_denied: bool,
}

#[derive(Clone, Default)]
pub struct FakeSystem(pub Arc<Mutex<FakeMachine>>);

impl FakeSystem {
    pub fn laptop() -> Self {
        FakeSystem(Arc::new(Mutex::new(FakeMachine {
            active_scheme: SCHEME_BALANCED.into(),
            overlay: None,
            schemes: vec![SCHEME_BALANCED.into(), SCHEME_HIGH.into()],
            hags: Some(true),
            ..Default::default()
        })))
    }
    pub fn m(&self) -> std::sync::MutexGuard<'_, FakeMachine> {
        self.0.lock().expect("fake machine")
    }
}

impl SystemApi for FakeSystem {
    fn active_power_scheme(&self) -> Option<String> {
        Some(self.m().active_scheme.clone())
    }
    fn power_overlay(&self) -> Option<String> {
        self.m().overlay.clone()
    }
    fn power_scheme_exists(&self, guid: &str) -> bool {
        self.m().schemes.iter().any(|s| s == guid)
    }
    fn reg_get_dword(&self, path: &str, name: &str) -> PerfResult<Option<u32>> {
        Ok(self.m().registry.get(&(path.to_string(), name.to_string())).copied())
    }
    fn reg_set_dword(&self, path: &str, name: &str, value: Option<u32>) -> PerfResult<()> {
        let k = (path.to_string(), name.to_string());
        match value {
            Some(v) => self.m().registry.insert(k, v),
            None => self.m().registry.remove(&k),
        };
        Ok(())
    }
    fn hags_enabled(&self) -> Option<bool> {
        self.m().hags
    }
    fn processes(&self) -> Vec<ProcEntry> {
        self.m().procs.clone()
    }
    fn is_alive(&self, pid: u32) -> bool {
        self.m().procs.iter().any(|p| p.pid == pid)
    }
    fn close_process(&self, pid: u32) -> PerfResult<()> {
        self.m().procs.retain(|p| p.pid != pid);
        Ok(())
    }
    fn start_process(&self, exe: &Path) -> PerfResult<()> {
        let mut m = self.m();
        m.started.push(exe.to_path_buf());
        let pid = 10_000 + m.started.len() as u32;
        let name = exe.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        m.procs.push(ProcEntry { pid, name, exe: Some(exe.to_path_buf()) });
        Ok(())
    }
}

#[derive(Clone)]
pub struct FakeAdmin(pub FakeSystem);

#[l911_core::async_trait]
impl AdminApi for FakeAdmin {
    async fn set_power_plan(&self, guid: &str) -> PerfResult<String> {
        let mut m = self.0.m();
        if m.admin_denied {
            return Err(PerfError::System("core.helper: denied".into()));
        }
        Ok(std::mem::replace(&mut m.active_scheme, guid.to_string()))
    }
    async fn restore_power_plan(&self, guid: Option<&str>) -> PerfResult<()> {
        let mut m = self.0.m();
        m.active_scheme = guid.ok_or_else(|| PerfError::System("no saved plan".into()))?.to_string();
        Ok(())
    }
    async fn purge_standby_list(&self) -> PerfResult<()> {
        let mut m = self.0.m();
        if m.admin_denied {
            return Err(PerfError::System("core.helper: denied".into()));
        }
        m.purges += 1;
        Ok(())
    }
    async fn set_process_priority(&self, pid: u32, level: PriorityLevel) -> PerfResult<()> {
        let mut m = self.0.m();
        if !m.procs.iter().any(|p| p.pid == pid) {
            return Err(PerfError::System("no such process".into()));
        }
        if level == PriorityLevel::Normal {
            m.priorities.remove(&pid);
        } else {
            m.priorities.insert(pid, level);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deny_list() {
        for n in ["explorer.exe", "FiveM.exe", "FiveM_b3258_GTAProcess.exe", "svchost.exe", "steam.exe", "NVIDIA Share.exe"] {
            assert!(close_denied(n), "{n}");
        }
        for n in ["Discord.exe", "chrome.exe", "Spotify.exe"] {
            assert!(!close_denied(n), "{n}");
        }
    }

    /// Read-only checks against this machine (nothing is written).
    #[cfg(windows)]
    #[test]
    fn real_reads() {
        let s = RealSystem;
        let active = s.active_power_scheme().expect("active scheme");
        assert!(s.power_scheme_exists(&active));
        assert!(!s.power_scheme_exists("00000000-0000-0000-0000-000000000001"));
        assert!(!s.processes().is_empty());
        assert!(s.is_alive(std::process::id()));
        let _ = s.hags_enabled();
        let _ = s.power_overlay();
    }

    /// Real HKCU write → read → delete on a throw-away key under `Software\911LauncherTest`.
    #[cfg(windows)]
    #[test]
    fn real_registry_roundtrip_on_a_test_key() {
        let s = RealSystem;
        let path = format!(r"Software\911LauncherTest\perf-{}", std::process::id());
        assert_eq!(s.reg_get_dword(&path, "V").unwrap(), None);
        s.reg_set_dword(&path, "V", Some(7)).unwrap();
        assert_eq!(s.reg_get_dword(&path, "V").unwrap(), Some(7));
        s.reg_set_dword(&path, "V", None).unwrap();
        assert_eq!(s.reg_get_dword(&path, "V").unwrap(), None);
        let _ = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).delete_subkey_all(r"Software\911LauncherTest");
    }
}
