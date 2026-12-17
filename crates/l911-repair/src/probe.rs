//! Read-only facts about the machine. Behind a trait so the checks run on fakes in tests.
//! Real implementation: registry (`winreg`), `GlobalMemoryStatusEx`, `GetDiskFreeSpaceExW`,
//! the process list from core's `SysinfoSource` (docs/findings/repair.md §5).

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MemoryInfo {
    pub total_ram: u64,
    /// Page-file capacity = commit limit − physical RAM.
    pub pagefile: u64,
    /// `PagingFiles` registry value says "system managed" (or no explicit sizes).
    pub pagefile_system_managed: bool,
    /// No page file at all.
    pub pagefile_disabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuDriver {
    pub name: String,
    pub provider: String,
    pub version: String,
    /// `YYYY-MM-DD` when the registry date parses.
    pub date: Option<String>,
    /// Days since `date`.
    pub age_days: Option<u32>,
}

impl GpuDriver {
    pub fn vendor(&self) -> &'static str {
        let s = format!("{} {}", self.name, self.provider).to_ascii_lowercase();
        if s.contains("nvidia") {
            "nvidia"
        } else if s.contains("amd") || s.contains("advanced micro") || s.contains("radeon") {
            "amd"
        } else if s.contains("intel") {
            "intel"
        } else {
            "other"
        }
    }
    pub fn is_discrete(&self) -> bool {
        matches!(self.vendor(), "nvidia" | "amd")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VcRedist {
    pub installed: bool,
    pub version: Option<String>,
}

pub trait SystemProbe: Send + Sync {
    /// Free bytes on the volume holding `path`.
    fn disk_free(&self, path: &Path) -> Option<u64>;
    fn memory(&self) -> Option<MemoryInfo>;
    fn gpu_drivers(&self) -> Vec<GpuDriver>;
    fn vcredist_x64(&self) -> VcRedist;
    /// Versions of `Microsoft.NETCore.App` found (e.g. `10.0.10`).
    fn dotnet_runtimes(&self) -> Vec<String>;
    /// Running process image names.
    fn process_names(&self) -> Vec<String>;
    /// GTA install folders other software registered (Rockstar, Steam, Epic keys).
    fn gta_install_candidates(&self) -> Vec<PathBuf>;
}

// ---------------------------------------------------------------- helpers (pure, tested)

/// Registry `DriverDate` is `M-D-YYYY`. Returns `(y, m, d)`.
pub fn parse_driver_date(s: &str) -> Option<(i32, u32, u32)> {
    let mut it = s.trim().split('-');
    let m: u32 = it.next()?.parse().ok()?;
    let d: u32 = it.next()?.parse().ok()?;
    let y: i32 = it.next()?.parse().ok()?;
    ((1..=12).contains(&m) && (1..=31).contains(&d) && y > 1990).then_some((y, m, d))
}

/// Days since 1970-01-01 (proleptic Gregorian).
pub fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y } as i64;
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = m as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn age_days(date: (i32, u32, u32), now_ms: i64) -> u32 {
    let today = now_ms.div_euclid(86_400_000);
    (today - days_from_civil(date.0, date.1, date.2)).max(0) as u32
}

/// `PagingFiles` (REG_MULTI_SZ): `?:\pagefile.sys` = automatic for every drive,
/// `C:\pagefile.sys 0 0` = system managed, `C:\pagefile.sys 4096 8192` = custom, empty = none.
pub fn paging_files_system_managed(lines: &[String]) -> (bool, bool) {
    let lines: Vec<&str> = lines.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
    if lines.is_empty() {
        return (false, true);
    }
    let managed = lines.iter().all(|l| {
        let parts: Vec<&str> = l.split_whitespace().collect();
        l.starts_with('?') || parts.len() < 3 || (parts[1] == "0" && parts[2] == "0")
    });
    (managed, false)
}

/// Picks `Microsoft.NETCore.App` versions from `<dotnet root>\shared\Microsoft.NETCore.App\*`.
pub fn dotnet_versions_in(root: &Path) -> Vec<String> {
    let dir = root.join("shared").join("Microsoft.NETCore.App");
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.path().is_dir())
                .filter_map(|e| e.file_name().to_str().map(str::to_string))
                .filter(|n| n.chars().next().is_some_and(|c| c.is_ascii_digit()))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

// ---------------------------------------------------------------- Windows

#[derive(Default)]
pub struct RealProbe;

#[cfg(windows)]
mod win {
    use super::*;
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};
    use winreg::RegKey;

    fn hklm(path: &str) -> Option<RegKey> {
        RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(path, KEY_READ | KEY_WOW64_64KEY).ok()
    }

    impl SystemProbe for RealProbe {
        fn disk_free(&self, path: &Path) -> Option<u64> {
            use std::os::windows::ffi::OsStrExt;
            use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
            // Walk up to an existing directory (the volume root at worst).
            let mut p = path.to_path_buf();
            while !p.exists() {
                p = p.parent()?.to_path_buf();
            }
            let wide: Vec<u16> = p.as_os_str().encode_wide().chain(Some(0)).collect();
            let mut free: u64 = 0;
            // SAFETY: valid NUL-terminated wide string, out pointer to a local u64.
            let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
            (ok != 0).then_some(free)
        }

        fn memory(&self) -> Option<MemoryInfo> {
            use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
            let mut st: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
            st.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
            // SAFETY: dwLength set, pointer to a local struct.
            if unsafe { GlobalMemoryStatusEx(&mut st) } == 0 {
                return None;
            }
            let lines: Vec<String> = hklm(r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management")
                .and_then(|k| k.get_value::<Vec<String>, _>("PagingFiles").ok())
                .unwrap_or_default();
            let (managed, disabled) = paging_files_system_managed(&lines);
            Some(MemoryInfo {
                total_ram: st.ullTotalPhys,
                pagefile: st.ullTotalPageFile.saturating_sub(st.ullTotalPhys),
                pagefile_system_managed: managed,
                pagefile_disabled: disabled,
            })
        }

        fn gpu_drivers(&self) -> Vec<GpuDriver> {
            let Some(class) = hklm(r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}") else {
                return vec![];
            };
            let now = l911_core::now_ms();
            class
                .enum_keys()
                .flatten()
                .filter(|k| k.len() == 4 && k.chars().all(|c| c.is_ascii_digit()))
                .filter_map(|k| class.open_subkey_with_flags(&k, KEY_READ).ok())
                .filter_map(|k| {
                    let name: String = k.get_value("DriverDesc").ok()?;
                    let date_raw: Option<String> = k.get_value("DriverDate").ok();
                    let date = date_raw.as_deref().and_then(parse_driver_date);
                    Some(GpuDriver {
                        name,
                        provider: k.get_value("ProviderName").unwrap_or_default(),
                        version: k.get_value("DriverVersion").unwrap_or_default(),
                        date: date.map(|(y, m, d)| format!("{y:04}-{m:02}-{d:02}")),
                        age_days: date.map(|d| age_days(d, now)),
                    })
                })
                .filter(|g| !g.name.to_ascii_lowercase().contains("basic display") && !g.name.to_ascii_lowercase().contains("remote"))
                .collect()
        }

        fn vcredist_x64(&self) -> VcRedist {
            for path in [r"SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64", r"SOFTWARE\WOW6432Node\Microsoft\VisualStudio\14.0\VC\Runtimes\x64"] {
                if let Some(k) = hklm(path) {
                    let installed: u32 = k.get_value("Installed").unwrap_or(0);
                    if installed == 1 {
                        return VcRedist { installed: true, version: k.get_value("Version").ok() };
                    }
                }
            }
            VcRedist { installed: false, version: None }
        }

        fn dotnet_runtimes(&self) -> Vec<String> {
            let mut roots: Vec<PathBuf> = Vec::new();
            for path in [r"SOFTWARE\WOW6432Node\dotnet\Setup\InstalledVersions\x64", r"SOFTWARE\dotnet\Setup\InstalledVersions\x64"] {
                if let Some(loc) = hklm(path).and_then(|k| k.get_value::<String, _>("InstallLocation").ok()) {
                    roots.push(PathBuf::from(loc));
                }
            }
            if let Some(pf) = std::env::var_os("ProgramFiles") {
                roots.push(PathBuf::from(pf).join("dotnet"));
            }
            if let Some(r) = std::env::var_os("DOTNET_ROOT") {
                roots.push(PathBuf::from(r));
            }
            let mut v: Vec<String> = roots.iter().flat_map(|r| dotnet_versions_in(r)).collect();
            v.sort();
            v.dedup();
            v
        }

        fn process_names(&self) -> Vec<String> {
            use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};
            let mut sys = System::new();
            sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
            sys.processes().values().map(|p| p.name().to_string_lossy().into_owned()).collect()
        }

        fn gta_install_candidates(&self) -> Vec<PathBuf> {
            let keys = [
                (r"SOFTWARE\WOW6432Node\Rockstar Games\Grand Theft Auto V", "InstallFolder"),
                (r"SOFTWARE\WOW6432Node\Rockstar Games\GTAV", "InstallFolderSteam"),
                (r"SOFTWARE\WOW6432Node\Rockstar Games\GTAV", "InstallFolderEpic"),
                (r"SOFTWARE\Rockstar Games\Grand Theft Auto V", "InstallFolder"),
            ];
            let mut out = Vec::new();
            for (path, value) in keys {
                if let Some(v) = hklm(path).and_then(|k| k.get_value::<String, _>(value).ok()) {
                    let mut p = PathBuf::from(v.trim().trim_end_matches('\\'));
                    // Steam's value points at `...\steamapps\common\Grand Theft Auto V\GTAV` on some installs.
                    if p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("GTAV")) && !p.join("GTA5.exe").exists() {
                        p.pop();
                    }
                    if !out.contains(&p) {
                        out.push(p);
                    }
                }
            }
            out
        }
    }
}

#[cfg(not(windows))]
impl SystemProbe for RealProbe {
    fn disk_free(&self, _: &Path) -> Option<u64> {
        None
    }
    fn memory(&self) -> Option<MemoryInfo> {
        None
    }
    fn gpu_drivers(&self) -> Vec<GpuDriver> {
        vec![]
    }
    fn vcredist_x64(&self) -> VcRedist {
        VcRedist { installed: false, version: None }
    }
    fn dotnet_runtimes(&self) -> Vec<String> {
        vec![]
    }
    fn process_names(&self) -> Vec<String> {
        vec![]
    }
    fn gta_install_candidates(&self) -> Vec<PathBuf> {
        vec![]
    }
}

/// Test double: every fact is a field.
#[derive(Debug, Clone, Default)]
pub struct FakeProbe {
    pub disk_free: Option<u64>,
    pub memory: Option<MemoryInfo>,
    pub gpus: Vec<GpuDriver>,
    pub vcredist: Option<VcRedist>,
    pub dotnet: Vec<String>,
    pub processes: Vec<String>,
    pub gta_candidates: Vec<PathBuf>,
}

impl FakeProbe {
    /// A healthy machine.
    pub fn healthy() -> Self {
        FakeProbe {
            disk_free: Some(200 << 30),
            memory: Some(MemoryInfo { total_ram: 16 << 30, pagefile: 24 << 30, pagefile_system_managed: true, pagefile_disabled: false }),
            gpus: vec![GpuDriver {
                name: "NVIDIA GeForce RTX 4060 Laptop GPU".into(),
                provider: "NVIDIA".into(),
                version: "32.0.16.2147".into(),
                date: Some("2026-11-28".into()),
                age_days: Some(19),
            }],
            vcredist: Some(VcRedist { installed: true, version: Some("v14.52.37025.00".into()) }),
            dotnet: vec!["10.0.10".into()],
            processes: vec!["explorer.exe".into()],
            gta_candidates: vec![],
        }
    }
}

impl SystemProbe for FakeProbe {
    fn disk_free(&self, _: &Path) -> Option<u64> {
        self.disk_free
    }
    fn memory(&self) -> Option<MemoryInfo> {
        self.memory.clone()
    }
    fn gpu_drivers(&self) -> Vec<GpuDriver> {
        self.gpus.clone()
    }
    fn vcredist_x64(&self) -> VcRedist {
        self.vcredist.clone().unwrap_or(VcRedist { installed: false, version: None })
    }
    fn dotnet_runtimes(&self) -> Vec<String> {
        self.dotnet.clone()
    }
    fn process_names(&self) -> Vec<String> {
        self.processes.clone()
    }
    fn gta_install_candidates(&self) -> Vec<PathBuf> {
        self.gta_candidates.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn driver_date_and_age() {
        assert_eq!(parse_driver_date("11-28-2026"), Some((2026, 11, 28)));
        assert_eq!(parse_driver_date("4-28-2025"), Some((2025, 4, 28)));
        assert_eq!(parse_driver_date("garbage"), None);
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
        let now = days_from_civil(2026, 12, 17) * 86_400_000;
        assert_eq!(age_days((2026, 11, 28), now), 19);
        assert_eq!(age_days((2025, 4, 28), now), 598);
    }

    #[test]
    fn paging_files_values() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(paging_files_system_managed(&s(&["?:\\pagefile.sys"])), (true, false));
        assert_eq!(paging_files_system_managed(&s(&["C:\\pagefile.sys 0 0"])), (true, false));
        assert_eq!(paging_files_system_managed(&s(&["C:\\pagefile.sys 4096 8192"])), (false, false));
        assert_eq!(paging_files_system_managed(&s(&[])), (false, true));
    }

    #[test]
    fn dotnet_versions_from_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path().join("shared/Microsoft.NETCore.App");
        std::fs::create_dir_all(d.join("8.0.21")).unwrap();
        std::fs::create_dir_all(d.join("10.0.10")).unwrap();
        std::fs::write(d.join("readme.txt"), b"x").unwrap();
        assert_eq!(dotnet_versions_in(tmp.path()), vec!["10.0.10".to_string(), "8.0.21".to_string()]);
    }

    #[test]
    fn vendor_detection() {
        let g = |n: &str, p: &str| GpuDriver { name: n.into(), provider: p.into(), version: String::new(), date: None, age_days: None };
        assert_eq!(g("NVIDIA GeForce RTX 4060", "NVIDIA").vendor(), "nvidia");
        assert_eq!(g("AMD Radeon RX 7600", "Advanced Micro Devices, Inc.").vendor(), "amd");
        assert_eq!(g("Intel(R) UHD Graphics", "Intel Corporation").vendor(), "intel");
        assert!(!g("Intel(R) UHD Graphics", "Intel Corporation").is_discrete());
    }
}
