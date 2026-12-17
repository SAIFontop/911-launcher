//! Per-section JSON settings (SYSTEM.md 1.9).
//!
//! `settings/<section>.json` = `{ "version": <u32>, "data": { ... } }`, written atomically.
//! Each section declares a struct implementing [`SectionSettings`] (with `#[serde(default)]` so new
//! fields get their default) and registers it once with [`SettingsStore::register`] so the generic
//! `core_settings_get/set` commands can read and validate it.

use crate::backup::GcPolicy;
use crate::error::{CoreError, Result};
use crate::fsutil;
use crate::paths::PathOverrides;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use specta::Type;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock};
use tokio::sync::broadcast;

pub trait SectionSettings: Serialize + DeserializeOwned + Default + Send + Sync + 'static {
    /// File stem: `settings/<SECTION>.json`. `[a-z0-9_-]+`.
    const SECTION: &'static str;
    /// Bump when the shape changes incompatibly, and handle it in [`SectionSettings::migrate`].
    const VERSION: u32;

    /// Converts data written by an older `from` version. Default: lenient deserialize
    /// (unknown fields ignored, missing fields defaulted).
    fn migrate(from: u32, data: serde_json::Value) -> Result<Self> {
        let _ = from;
        serde_json::from_value(data).map_err(|e| CoreError::Settings(format!("{}: {e}", Self::SECTION)))
    }
}

#[derive(Serialize, Deserialize)]
struct Envelope {
    version: u32,
    data: serde_json::Value,
}

type LoadFn = fn(&SettingsStore) -> Result<serde_json::Value>;
type SetFn = fn(&SettingsStore, serde_json::Value) -> Result<serde_json::Value>;

pub struct SettingsStore {
    dir: PathBuf,
    registry: RwLock<HashMap<String, (LoadFn, SetFn)>>,
    write: Mutex<()>,
    changed: broadcast::Sender<String>,
}

fn valid_section(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

impl SettingsStore {
    pub fn new(dir: &Path) -> Self {
        let (changed, _) = broadcast::channel(64);
        let s = SettingsStore { dir: dir.to_path_buf(), registry: RwLock::new(HashMap::new()), write: Mutex::new(()), changed };
        s.register::<AppSettings>();
        s
    }

    pub fn file(&self, section: &str) -> PathBuf {
        self.dir.join(format!("{section}.json"))
    }

    /// Makes `T` reachable through [`Self::get_json`] / [`Self::set_json`].
    pub fn register<T: SectionSettings>(&self) {
        assert!(valid_section(T::SECTION), "invalid settings section name {}", T::SECTION);
        fn load<T: SectionSettings>(s: &SettingsStore) -> Result<serde_json::Value> {
            Ok(serde_json::to_value(s.load::<T>()?)?)
        }
        fn set<T: SectionSettings>(s: &SettingsStore, v: serde_json::Value) -> Result<serde_json::Value> {
            let typed: T = serde_json::from_value(v).map_err(|e| CoreError::Settings(format!("{}: {e}", T::SECTION)))?;
            s.save(&typed)?;
            Ok(serde_json::to_value(typed)?)
        }
        self.registry.write().expect("settings registry").insert(T::SECTION.to_string(), (load::<T>, set::<T>));
    }

    /// Reads the section; missing file → `T::default()`; older version → migrated and rewritten.
    pub fn load<T: SectionSettings>(&self) -> Result<T> {
        let path = self.file(T::SECTION);
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(T::default()),
            Err(e) => return Err(CoreError::io(&path)(e)),
        };
        let env: Envelope = serde_json::from_slice(&bytes).map_err(|e| CoreError::Settings(format!("{}: {e}", T::SECTION)))?;
        if env.version == T::VERSION {
            return serde_json::from_value(env.data).map_err(|e| CoreError::Settings(format!("{}: {e}", T::SECTION)));
        }
        if env.version > T::VERSION {
            tracing::warn!(section = T::SECTION, file = env.version, ours = T::VERSION, "settings written by a newer version");
        }
        let migrated = T::migrate(env.version, env.data)?;
        self.save(&migrated)?;
        Ok(migrated)
    }

    pub fn save<T: SectionSettings>(&self, value: &T) -> Result<()> {
        let env = Envelope { version: T::VERSION, data: serde_json::to_value(value)? };
        {
            let _g = self.write.lock().expect("settings write");
            fsutil::write_json_atomic(&self.file(T::SECTION), &env)?;
        }
        let _ = self.changed.send(T::SECTION.to_string());
        Ok(())
    }

    /// Load, change, save. Returns the saved value.
    pub fn update<T: SectionSettings>(&self, f: impl FnOnce(&mut T)) -> Result<T> {
        let mut v = self.load::<T>()?;
        f(&mut v);
        self.save(&v)?;
        Ok(v)
    }

    /// Current value of a registered section as JSON.
    pub fn get_json(&self, section: &str) -> Result<serde_json::Value> {
        let f = self.lookup(section)?.0;
        f(self)
    }

    /// Validates `value` against the registered type, saves it, and returns the normalized value.
    pub fn set_json(&self, section: &str, value: serde_json::Value) -> Result<serde_json::Value> {
        let f = self.lookup(section)?.1;
        f(self, value)
    }

    pub fn sections(&self) -> Vec<String> {
        let mut v: Vec<String> = self.registry.read().expect("settings registry").keys().cloned().collect();
        v.sort();
        v
    }

    /// Receives the section name after every save.
    pub fn subscribe(&self) -> broadcast::Receiver<String> {
        self.changed.subscribe()
    }

    fn lookup(&self, section: &str) -> Result<(LoadFn, SetFn)> {
        if !valid_section(section) {
            return Err(CoreError::Settings(format!("invalid section {section:?}")));
        }
        self.registry
            .read()
            .expect("settings registry")
            .get(section)
            .copied()
            .ok_or_else(|| CoreError::Settings(format!("unknown section {section:?}")))
    }
}

/// `settings/app.json` — owned by core.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct AppSettings {
    /// Manual path overrides (empty = auto-detect).
    pub paths: PathOverrides,
    /// UI language code.
    pub language: String,
    /// Keep running in the tray when the window closes.
    pub run_in_tray: bool,
    /// Backup retention (`gc`).
    pub backup_retention: GcPolicy,
    /// Preflight step 9: how long to wait for `GameStarted`.
    pub follow_timeout_s: u32,
}

impl Default for AppSettings {
    fn default() -> Self {
        AppSettings {
            paths: PathOverrides::default(),
            language: "ar".into(),
            run_in_tray: true,
            backup_retention: GcPolicy::default(),
            follow_timeout_s: 60,
        }
    }
}

impl SectionSettings for AppSettings {
    const SECTION: &'static str = "app";
    const VERSION: u32 = 1;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
    #[serde(default)]
    struct Demo {
        a: u32,
        renamed: String,
    }
    impl SectionSettings for Demo {
        const SECTION: &'static str = "demo";
        const VERSION: u32 = 2;
        fn migrate(from: u32, mut data: serde_json::Value) -> Result<Self> {
            if from == 1 {
                if let Some(old) = data.get("old_name").cloned() {
                    data["renamed"] = old;
                }
            }
            serde_json::from_value(data).map_err(|e| CoreError::Settings(e.to_string()))
        }
    }

    #[test]
    fn defaults_roundtrip_and_versioned_file() {
        let d = tempfile::tempdir().unwrap();
        let s = SettingsStore::new(d.path());
        assert_eq!(s.load::<AppSettings>().unwrap(), AppSettings::default());
        let mut rx = s.subscribe();
        let saved = s.update::<AppSettings>(|a| a.language = "en".into()).unwrap();
        assert_eq!(rx.try_recv().unwrap(), "app");
        assert_eq!(s.load::<AppSettings>().unwrap(), saved);
        let raw: serde_json::Value = serde_json::from_slice(&std::fs::read(s.file("app")).unwrap()).unwrap();
        assert_eq!(raw["version"], 1);
        assert_eq!(raw["data"]["language"], "en");
    }

    #[test]
    fn migration_from_older_version() {
        let d = tempfile::tempdir().unwrap();
        let s = SettingsStore::new(d.path());
        std::fs::write(s.file("demo"), br#"{"version":1,"data":{"a":3,"old_name":"x"}}"#).unwrap();
        assert_eq!(s.load::<Demo>().unwrap(), Demo { a: 3, renamed: "x".into() });
        let raw: serde_json::Value = serde_json::from_slice(&std::fs::read(s.file("demo")).unwrap()).unwrap();
        assert_eq!(raw["version"], 2, "rewritten at the current version");
    }

    #[test]
    fn json_api_validates_and_rejects_unknown() {
        let d = tempfile::tempdir().unwrap();
        let s = SettingsStore::new(d.path());
        s.register::<Demo>();
        assert_eq!(s.sections(), vec!["app", "demo"]);
        let v = s.set_json("demo", serde_json::json!({ "a": 5 })).unwrap();
        assert_eq!(v, serde_json::json!({ "a": 5, "renamed": "" }));
        assert_eq!(s.get_json("demo").unwrap()["a"], 5);
        assert!(s.set_json("demo", serde_json::json!({ "a": "nope" })).is_err());
        assert!(s.get_json("../x").is_err());
        assert!(s.get_json("nosuch").is_err());
    }
}
