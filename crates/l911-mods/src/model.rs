//! Types shared by the service, the database and the UI (exported to `ipc.gen.ts`).

use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::BTreeMap;

pub type ModId = String;

/// SYSTEM.md 2.3.5. Order = how restrictive (the most restrictive file decides a mod's category).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Audio,
    Graphics,
    Models,
    GameplayData,
    Scripts,
    Plugin,
}

impl Category {
    pub fn as_str(self) -> &'static str {
        match self {
            Category::Audio => "audio",
            Category::Graphics => "graphics",
            Category::Models => "models",
            Category::GameplayData => "gameplay_data",
            Category::Scripts => "scripts",
            Category::Plugin => "plugin",
        }
    }
    pub fn parse(s: &str) -> Option<Category> {
        Some(match s {
            "audio" => Category::Audio,
            "graphics" => Category::Graphics,
            "models" => Category::Models,
            "gameplay_data" => Category::GameplayData,
            "scripts" => Category::Scripts,
            "plugin" => Category::Plugin,
            _ => return None,
        })
    }
}

/// Which detector recognised the package (2.3.2), or which editor made the mod.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ModKind {
    Pkg911,
    Oiv,
    Rpf,
    VisualData,
    LooseAsset,
    Settings,
    Plugin,
    /// A graphics preset from `rules/mods_graphics_presets.json` (native data only).
    GraphicsPreset,
    /// Values changed in the graphics editor.
    GraphicsEdit,
    /// Weapon stat edits (locked to private servers / local play).
    WeaponsEdit,
}

impl ModKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ModKind::Pkg911 => "pkg911",
            ModKind::Oiv => "oiv",
            ModKind::Rpf => "rpf",
            ModKind::VisualData => "visual_data",
            ModKind::LooseAsset => "loose_asset",
            ModKind::Settings => "settings",
            ModKind::Plugin => "plugin",
            ModKind::GraphicsPreset => "graphics_preset",
            ModKind::GraphicsEdit => "graphics_edit",
            ModKind::WeaponsEdit => "weapons_edit",
        }
    }
    pub fn parse(s: &str) -> ModKind {
        match s {
            "pkg911" => ModKind::Pkg911,
            "oiv" => ModKind::Oiv,
            "rpf" => ModKind::Rpf,
            "visual_data" => ModKind::VisualData,
            "settings" => ModKind::Settings,
            "plugin" => ModKind::Plugin,
            "graphics_preset" => ModKind::GraphicsPreset,
            "graphics_edit" => ModKind::GraphicsEdit,
            "weapons_edit" => ModKind::WeaponsEdit,
            _ => ModKind::LooseAsset,
        }
    }
    /// Made by an editor of this section, not imported.
    pub fn is_builtin(self) -> bool {
        matches!(self, ModKind::GraphicsPreset | ModKind::GraphicsEdit | ModKind::WeaponsEdit)
    }
}

/// `mod_files.target_kind` (SYSTEM.md 2.3 tables).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum TargetKind {
    /// A whole file under FiveM.app (or CitizenFX).
    File,
    /// An entry inside a `mods\` archive.
    RpfEntry,
    /// One value inside a native data file (visualsettings, timecycle, weather, weapons.meta, gta5_settings).
    XmlValue,
}

impl TargetKind {
    pub fn as_str(self) -> &'static str {
        match self {
            TargetKind::File => "file",
            TargetKind::RpfEntry => "rpf_entry",
            TargetKind::XmlValue => "xml_value",
        }
    }
    pub fn parse(s: &str) -> TargetKind {
        match s {
            "rpf_entry" => TargetKind::RpfEntry,
            "xml_value" => TargetKind::XmlValue,
            _ => TargetKind::File,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    Warn,
    Danger,
}

/// A remark on a package, a plan or a mod. `code` is translated by the UI (`mods:warn.<code>`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Warning {
    pub code: String,
    pub severity: Severity,
    pub file: Option<String>,
    pub detail: Option<String>,
}

impl Warning {
    pub fn new(code: &str, severity: Severity, file: Option<&str>, detail: Option<String>) -> Self {
        Warning { code: code.into(), severity, file: file.map(str::to_string), detail }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct StagedFile {
    /// `/`-separated path relative to the package root.
    pub path: String,
    pub size: u64,
    pub hash: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Detection {
    pub kind: ModKind,
    pub confidence: f32,
    /// Files this detector claims.
    pub files: Vec<String>,
}

/// Result of step 1 (import) + 2 (detection) + the security part of 3.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct StagingInfo {
    pub staging_id: String,
    pub source_name: String,
    pub source_hash: String,
    pub files: Vec<StagedFile>,
    pub total_size: u64,
    pub detections: Vec<Detection>,
    pub kind: ModKind,
    pub name: String,
    pub version: Option<String>,
    pub author: Option<String>,
    pub warnings: Vec<Warning>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    New,
    Replace,
    Merge,
    Delete,
}

/// One operation of the plan (step 4), shown to the user (step 5).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PlanOp {
    pub target: String,
    pub target_kind: TargetKind,
    /// Human-readable target (`mods\update\update.rpf › common/data/x.meta`).
    pub display: String,
    pub source: Option<String>,
    pub change: ChangeKind,
    pub category: Category,
    /// Installed mods that already touch this target.
    pub conflicts_with: Vec<ModId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct PureCompat {
    pub level0: bool,
    pub level1: bool,
    pub level2: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Plan {
    pub staging_id: String,
    pub name: String,
    pub version: Option<String>,
    pub kind: ModKind,
    pub category: Category,
    pub ops: Vec<PlanOp>,
    pub warnings: Vec<Warning>,
    /// Package files whose game target could not be found: the user picks one (`InstallOptions.targets`).
    pub needs_target: Vec<String>,
    /// `.asi`/`.dll` present: install needs `accept_plugins`.
    pub needs_consent: bool,
    /// Archives that will be copied from the game into `mods\` first.
    pub archives_to_copy: Vec<String>,
    pub compat: PureCompat,
    pub new_files: u32,
    pub replaced: u32,
    pub merged: u32,
    pub deleted: u32,
    /// A rejection (security) — install is refused.
    pub blocked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct TargetChoice {
    pub file: String,
    /// `rpf:<archive under FiveM.app>|<entry>` or `file:<path under FiveM.app>`.
    pub target: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct InstallOptions {
    pub name: Option<String>,
    pub accept_plugins: bool,
    pub targets: Vec<TargetChoice>,
    /// Install disabled (files kept in the store, nothing written to the game).
    pub disabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum StepState {
    Running,
    Ok,
    Failed,
    RolledBack,
}

/// `mods://progress` — live step of an install / uninstall / toggle (steps of SYSTEM.md 2.3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Progress {
    pub op_id: String,
    pub mod_id: Option<ModId>,
    pub step: u8,
    pub state: StepState,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ModInfo {
    pub id: ModId,
    pub name: String,
    pub version: Option<String>,
    pub author: Option<String>,
    pub kind: ModKind,
    pub category: Category,
    pub source_hash: String,
    pub installed_at: i64,
    pub enabled: bool,
    /// Higher wins a conflict.
    pub load_order: i64,
    pub backup_id: Option<String>,
    pub targets: u32,
    pub warnings: Vec<Warning>,
    /// Disabled for the current game session by PLAY (pureLevel / private-server lock).
    pub temp_disabled: bool,
    /// `data:image/...;base64,…` from the package (cover/preview image), if any.
    pub preview: Option<String>,
    pub compat: PureCompat,
    pub conflicts: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ModFileRow {
    pub target: String,
    pub target_kind: TargetKind,
    pub display: String,
    pub hash: Option<String>,
    pub op: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ConflictMod {
    pub mod_id: ModId,
    pub name: String,
    pub load_order: i64,
    pub enabled: bool,
    pub value: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Conflict {
    pub target: String,
    pub target_kind: TargetKind,
    pub display: String,
    /// Highest load order first.
    pub mods: Vec<ConflictMod>,
    pub winner: Option<ModId>,
    /// The winner was picked by the user for this value (not by load order).
    pub picked: bool,
    /// Every mod writes the same content/value: nothing to decide.
    pub same: bool,
    /// Value-level target: the user may pick per value.
    pub mergeable: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct CompatItem {
    pub mod_id: ModId,
    pub name: String,
    pub category: Category,
    /// `pure_level` | `private_server`
    pub reason: String,
    /// `confirmed` | `likely` (from rules/pure_level.json)
    pub confidence: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct CompatReport {
    pub pure_level: u8,
    pub allowed: Vec<CompatItem>,
    pub blocked: Vec<CompatItem>,
    /// Unresolved overlaps between enabled mods (same as `conflicts().len()` minus identical ones).
    pub conflicts: u32,
}

/// A mod whose files are not on disk as the launcher left them (Repair check `mods.broken`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct BrokenMod {
    pub mod_id: ModId,
    pub name: String,
    /// `missing` | `changed` | `payload_missing`
    pub reason: String,
    /// The first target that failed, for display.
    pub target: String,
}

/// `plugin:l911-mods|health` (contract with Repair, docs/requests/repair.md).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ModsHealth {
    pub broken: Vec<BrokenMod>,
    /// Overlaps with different content and no user pick (load order decides them).
    pub unresolved_conflicts: u32,
}

/// `ModsActiveSet` (docs/requests/crash.md §7): the mods FiveM will actually load.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ActiveSet {
    pub mod_ids: Vec<ModId>,
    pub at: i64,
}

// ------------------------------------------------------------------ profiles

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum ProfileKind {
    Play,
    Photo,
    Performance,
    #[default]
    Custom,
}

impl ProfileKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ProfileKind::Play => "Play",
            ProfileKind::Photo => "Photo",
            ProfileKind::Performance => "Performance",
            ProfileKind::Custom => "Custom",
        }
    }
    pub fn parse(s: &str) -> ProfileKind {
        match s {
            "Play" => ProfileKind::Play,
            "Photo" => ProfileKind::Photo,
            "Performance" => ProfileKind::Performance,
            _ => ProfileKind::Custom,
        }
    }
}

/// A `gta5_settings.xml` value, key as in `schemas/gta5_settings.json` (`graphics/LodScale`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct XmlChange {
    pub key: String,
    pub value: String,
}

/// A `visualsettings.dat` value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct VisualChange {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub kind: ProfileKind,
    /// The mods enabled by this profile (ignored when `keep_mods`).
    pub mods: Vec<ModId>,
    pub settings_overrides: Vec<XmlChange>,
    pub visual_overrides: Vec<VisualChange>,
    pub builtin: bool,
    /// Built-in profiles leave the enabled mods as they are.
    pub keep_mods: bool,
    /// `perf_auto` for the Auto profile.
    pub source: Option<String>,
    pub active: bool,
    /// Real in-game screenshots taken with this profile (newest first), as file names.
    pub screenshots: Vec<String>,
}

// ------------------------------------------------------------------ weapons

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct WeaponStat {
    pub key: String,
    /// Game value.
    pub base: String,
    /// Our edit, if any.
    pub edited: Option<String>,
    pub min: f64,
    pub max: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct WeaponInfo {
    pub name: String,
    pub model: Option<String>,
    pub audio: Option<String>,
    pub group: Option<String>,
    pub damage_type: Option<String>,
    pub stats: Vec<WeaponStat>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct WeaponsView {
    /// Game data could be read (needs the sidecar + GTA keys).
    pub available: bool,
    pub error: Option<l911_core::ErrorPayload>,
    pub weapons: Vec<WeaponInfo>,
    /// Private servers set in the mods settings (stat edits only work there or offline).
    pub private_servers: Vec<String>,
    /// The weapons-edit mod exists and is enabled.
    pub edits_enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct WeaponChange {
    pub weapon: String,
    pub stat: String,
    /// `None` = back to the game value.
    pub value: Option<String>,
}

/// Where the stat edits are meant to be used. Edits are refused unless `local` or the server is private.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct WeaponContext {
    pub server_key: Option<String>,
    pub local: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct WeaponPreview {
    pub weapon: String,
    pub model: String,
    /// Binary glTF, base64.
    pub glb_base64: String,
    pub meshes: u32,
    pub vertices: u32,
    pub triangles: u32,
}

// ------------------------------------------------------------------ graphics

/// Bilingual text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Text {
    pub en: String,
    #[serde(default)]
    pub ar: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct GraphicsValue {
    pub key: String,
    pub base: String,
    pub current: String,
    pub edited: Option<String>,
}

/// `file`: `visualsettings`, `weather`, or `timecycle:<w_name>` (e.g. `timecycle:w_clear`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct GraphicsDoc {
    pub file: String,
    pub available: bool,
    pub error: Option<l911_core::ErrorPayload>,
    pub values: Vec<GraphicsValue>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct GraphicsChange {
    pub file: String,
    pub key: String,
    /// `None` = back to the game value.
    pub value: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PresetChange {
    pub file: String,
    pub key: String,
    /// `set` = value, `mul` = game value × value (every number of the line).
    pub op: String,
    pub value: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Preset {
    pub id: String,
    pub name: Text,
    pub description: Text,
    pub changes: Vec<PresetChange>,
    pub applied: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct GraphicsSchema {
    /// `schemas/visualsettings.json` (owned by files).
    pub visualsettings: serde_json::Value,
    pub timecycle: serde_json::Value,
    pub weather: serde_json::Value,
    pub presets: Vec<Preset>,
}

// ------------------------------------------------------------------ status

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ModsStatus {
    pub fivem_found: bool,
    pub gta_found: bool,
    pub sidecar: bool,
    pub game_running: bool,
    pub mods_dir: Option<String>,
    pub installed: u32,
    pub enabled: u32,
    pub conflicts: u32,
    pub active_profile: Option<String>,
    /// Client `PureLevel` from CitizenFX.ini.
    pub client_pure_level: Option<u8>,
}

/// Section settings (`settings/mods.json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct ModsSettings {
    /// Server keys the user marked as "my private server" (weapon stat edits are allowed there).
    pub private_servers: Vec<String>,
    pub active_profile: Option<String>,
    /// Profile per server key (fallback when the PLAY request carries no profile).
    pub server_profiles: BTreeMap<String, String>,
    /// Refuse packages larger than this once unpacked (SYSTEM.md 2.3.4: 20 GB).
    pub max_unpacked_gb: u32,
}

impl Default for ModsSettings {
    fn default() -> Self {
        ModsSettings { private_servers: Vec::new(), active_profile: None, server_profiles: BTreeMap::new(), max_unpacked_gb: 20 }
    }
}

impl l911_core::SectionSettings for ModsSettings {
    const SECTION: &'static str = "mods";
    const VERSION: u32 = 1;
}

/// perf's auto-tune result (`settings/perf_auto.json`, `l911_perf::service::AutoProfile`).
/// Declared here with the same shape: sections share data through core, not crate dependencies.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PerfAutoProfile {
    pub values: BTreeMap<String, f64>,
}

impl l911_core::SectionSettings for PerfAutoProfile {
    const SECTION: &'static str = "perf_auto";
    const VERSION: u32 = 1;
}
