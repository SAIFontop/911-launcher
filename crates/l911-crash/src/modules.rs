//! Classifies loaded modules (game, FiveM, Windows, GPU driver, overlay, injector, third party).
//! The name lists live in `rules/crash_kb.json` (`module_classes`) so they update without a release.

use serde::Deserialize;

use crate::model::{ModuleCategory, PathKind};

#[derive(Debug, Clone, Default, Deserialize)]
pub struct NamedPattern {
    /// Case-insensitive file-name glob (`*` = any run of characters).
    pub pattern: String,
    pub label: String,
    /// Only match when loaded from one of these folder kinds (empty = anywhere). E.g.
    /// `dinput8.dll` is a Windows DLL in System32 but an ASI loader next to `GTA5.exe`.
    #[serde(default)]
    pub paths: Vec<PathKind>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ModuleClasses {
    pub game: Vec<String>,
    pub gpu_driver: Vec<NamedPattern>,
    pub overlay: Vec<NamedPattern>,
    pub injector: Vec<NamedPattern>,
    /// Well-known non-Windows modules that are expected in a game process (antivirus, Social Club…).
    pub trusted: Vec<NamedPattern>,
    /// Modules that ship with GTA V itself (allowed next to `GTA5.exe`).
    pub gta_files: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ModuleClassifier {
    classes: ModuleClasses,
}

/// Case-insensitive glob with `*` only.
pub fn glob(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let (mut pi, mut ti, mut star, mut mark) = (0usize, 0usize, None::<usize>, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

pub fn path_kind(full: &str) -> PathKind {
    let l = full.to_lowercase().replace('/', "\\");
    let after_drive = l.get(2..).unwrap_or("");
    if after_drive.starts_with("\\windows\\") {
        PathKind::Windows
    } else if l.contains("\\fivem.app\\") || l.contains("\\fivem\\") {
        PathKind::Fivem
    } else if l.contains("grand theft auto") || l.contains("\\gtav\\") || l.contains("\\gta v\\") || l.contains("\\gta5\\") {
        PathKind::Gta
    } else if after_drive.starts_with("\\program files") {
        PathKind::ProgramFiles
    } else if after_drive.starts_with("\\users\\") {
        PathKind::UserProfile
    } else {
        PathKind::Other
    }
}

impl ModuleClassifier {
    pub fn new(classes: ModuleClasses) -> Self {
        Self { classes }
    }

    fn find<'a>(list: &'a [NamedPattern], name: &str, kind: Option<PathKind>) -> Option<&'a NamedPattern> {
        list.iter().find(|p| glob(&p.pattern, name) && (p.paths.is_empty() || kind.is_some_and(|k| p.paths.contains(&k))))
    }

    /// Category and optional flag for a module, from its full path as stored in the dump.
    pub fn classify(&self, full_path: &str) -> (PathKind, ModuleCategory, Option<String>) {
        let name = crate::dump::file_name(full_path);
        let kind = path_kind(full_path);
        let lower = full_path.to_lowercase().replace('/', "\\");
        if self.classes.game.iter().any(|g| glob(g, &name)) {
            return (kind, ModuleCategory::Game, None);
        }
        // FiveM.app ships its own DLLs (even a scripthookv.dll); only its plugins folder is user content.
        let in_plugins = lower.contains("\\fivem.app\\plugins\\");
        if kind == PathKind::Fivem && !in_plugins {
            return (kind, ModuleCategory::Fivem, None);
        }
        if let Some(p) = Self::find(&self.classes.injector, &name, Some(kind)) {
            return (kind, ModuleCategory::Injector, Some(format!("injector: {}", p.label)));
        }
        if let Some(p) = Self::find(&self.classes.overlay, &name, Some(kind)) {
            return (kind, ModuleCategory::Overlay, Some(format!("overlay: {}", p.label)));
        }
        if Self::find(&self.classes.gpu_driver, &name, Some(kind)).is_some() {
            return (kind, ModuleCategory::GpuDriver, None);
        }
        if in_plugins {
            return (kind, ModuleCategory::ThirdParty, Some("loaded from FiveM.app\\plugins".into()));
        }
        if Self::find(&self.classes.trusted, &name, Some(kind)).is_some() {
            return (kind, ModuleCategory::System, None);
        }
        match kind {
            PathKind::Windows => (kind, ModuleCategory::System, None),
            PathKind::Gta if self.classes.gta_files.iter().any(|g| glob(g, &name)) => (kind, ModuleCategory::Game, None),
            PathKind::Gta => (kind, ModuleCategory::ThirdParty, Some("unknown module in the GTA V folder (ASI / script loader?)".into())),
            _ => (kind, ModuleCategory::ThirdParty, Some("third-party module loaded into the game".into())),
        }
    }

    /// Label of a known overlay/injector/driver, for evidence text.
    pub fn label(&self, name: &str) -> Option<String> {
        Self::find(&self.classes.injector, name, None)
            .or_else(|| Self::find(&self.classes.overlay, name, None))
            .or_else(|| Self::find(&self.classes.gpu_driver, name, None))
            .map(|p| p.label.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c() -> ModuleClassifier {
        ModuleClassifier::new(ModuleClasses {
            game: vec!["gta5.exe".into(), "fivem_*gtaprocess*".into()],
            gpu_driver: vec![NamedPattern { pattern: "nvwgf2um*.dll".into(), label: "NVIDIA".into(), paths: vec![] }],
            overlay: vec![NamedPattern { pattern: "discordhook64.dll".into(), label: "Discord".into(), paths: vec![] }],
            injector: vec![
                NamedPattern { pattern: "scripthookv.dll".into(), label: "Script Hook V".into(), paths: vec![] },
                NamedPattern { pattern: "dinput8.dll".into(), label: "ASI loader".into(), paths: vec![PathKind::Gta] },
            ],
            trusted: vec![NamedPattern { pattern: "mpoav.dll".into(), label: "Defender".into(), paths: vec![] }],
            gta_files: vec!["bink2w64.dll".into()],
        })
    }

    #[test]
    fn globbing() {
        assert!(glob("nvwgf2um*.dll", "NVWGF2UMX.DLL"));
        assert!(glob("*hook*", "DiscordHook64.dll"));
        assert!(!glob("nv*.dll", "ntdll.dll"));
        assert!(glob("a*b*c", "axxbyyc"));
        assert!(!glob("a*b*c", "axxbyy"));
    }

    #[test]
    fn classifies() {
        let c = c();
        assert_eq!(c.classify(r"C:\Users\x\AppData\Local\FiveM\FiveM.app\data\cache\subprocess\FiveM_b3258_GTAProcess.exe").1, ModuleCategory::Game);
        assert_eq!(c.classify(r"C:\Windows\System32\ntdll.dll").1, ModuleCategory::System);
        assert_eq!(c.classify(r"C:\Windows\System32\DriverStore\FileRepository\nv\nvwgf2umx.dll").1, ModuleCategory::GpuDriver);
        assert_eq!(c.classify(r"C:\Users\x\AppData\Local\Discord\app\DiscordHook64.dll").1, ModuleCategory::Overlay);
        assert_eq!(c.classify(r"C:\Users\x\AppData\Local\FiveM\FiveM.app\citizen-game-five.dll").1, ModuleCategory::Fivem);
        assert_eq!(c.classify(r"D:\Grand Theft Auto V\bink2w64.dll").1, ModuleCategory::Game);
        let (_, cat, flag) = c.classify(r"D:\Grand Theft Auto V\dinput8.dll");
        assert_eq!(cat, ModuleCategory::Injector);
        assert!(flag.is_some());
        // The same name in System32 is Windows' DirectInput.
        assert_eq!(c.classify(r"C:\Windows\System32\dinput8.dll"), (PathKind::Windows, ModuleCategory::System, None));
        let (_, cat, flag) = c.classify(r"D:\Grand Theft Auto V\unknown.dll");
        assert_eq!(cat, ModuleCategory::ThirdParty);
        assert!(flag.is_some());
        assert_eq!(c.classify(r"D:\Tools\weird.dll").1, ModuleCategory::ThirdParty);
        assert_eq!(c.classify(r"D:\Grand Theft Auto V\ScriptHookV.dll").1, ModuleCategory::Injector);
        // FiveM ships its own scripthookv.dll: not an injector there.
        assert_eq!(c.classify(r"C:\Users\x\AppData\Local\FiveM\FiveM.app\scripthookv.dll").1, ModuleCategory::Fivem);
        assert_eq!(c.classify(r"C:\Users\x\AppData\Local\FiveM\FiveM.app\plugins\thing.dll").1, ModuleCategory::ThirdParty);
        assert_eq!(c.classify(r"C:\ProgramData\Microsoft\Windows Defender\Platform\4.18\MpOAV.dll").1, ModuleCategory::System);
    }
}
