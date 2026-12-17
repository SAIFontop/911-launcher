//! Types shared by the analysis pipeline, the database and the UI (`ipc.gen.ts`).
//!
//! Addresses and offsets cross the IPC boundary as hex strings (`"0x1a2b"`): JavaScript numbers
//! cannot hold every 64-bit address, and the UI only displays them.

use serde::{Deserialize, Serialize};
use specta::Type;

/// How sure the report is about its cause (SYSTEM.md 2.5 step 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    Unknown,
    Likely,
    Confirmed,
}

impl Confidence {
    pub fn as_str(self) -> &'static str {
        match self {
            Confidence::Unknown => "unknown",
            Confidence::Likely => "likely",
            Confidence::Confirmed => "confirmed",
        }
    }
    pub fn parse(s: &str) -> Confidence {
        match s {
            "confirmed" => Confidence::Confirmed,
            "likely" => Confidence::Likely,
            _ => Confidence::Unknown,
        }
    }
}

/// What a loaded module is. Decided from its file name and the folder kind it was loaded from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ModuleCategory {
    /// GTA V / the FiveM game process image.
    Game,
    /// FiveM's own DLLs (inside `FiveM.app`).
    Fivem,
    /// Windows (`C:\Windows\…`).
    System,
    /// Graphics driver user-mode DLLs.
    GpuDriver,
    /// Known overlay / capture hooks (Discord, Steam, RTSS, OBS, …).
    Overlay,
    /// Known injectors, cheat or ASI loaders.
    Injector,
    /// Anything else loaded from outside Windows, FiveM and GTA.
    ThirdParty,
}

/// Where a module was loaded from. Only the kind is kept: full paths contain the user name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PathKind {
    Windows,
    Fivem,
    Gta,
    ProgramFiles,
    UserProfile,
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct LoadedModule {
    /// File name only, e.g. `nvwgf2umx.dll`.
    pub name: String,
    pub path_kind: PathKind,
    pub category: ModuleCategory,
    /// File version from the version resource, when the dump has it.
    pub version: Option<String>,
    pub base: String,
    pub size: u32,
    /// Why it is flagged (overlay / injector / unknown third-party), `None` when not flagged.
    pub flag: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Frame {
    /// Module file name, `None` when the address is outside every module.
    pub module: Option<String>,
    /// Offset inside the module (or the raw address when `module` is `None`), hex.
    pub offset: String,
    /// How the stack walker found it: `context`, `cfi`, `frame_pointer`, `scan`, …
    pub trust: String,
}

/// Memory state at crash time, from the dump streams and FiveM's `.gamelog`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct MemoryState {
    pub ram_total_mb: Option<u32>,
    pub ram_available_mb: Option<u32>,
    /// System memory load in percent.
    pub memory_load_pct: Option<u32>,
    pub commit_used_mb: Option<u32>,
    pub commit_limit_mb: Option<u32>,
    pub pagefile_total_mb: Option<u32>,
    pub pagefile_free_mb: Option<u32>,
    /// Game process private bytes / working set / virtual size.
    pub process_private_mb: Option<u32>,
    pub process_working_set_mb: Option<u32>,
    pub process_virtual_mb: Option<u32>,
    /// GTA streaming said it was out of memory (`.gamelog`).
    pub streaming_oom: Option<bool>,
    /// Last `PerfSample` before the crash.
    pub vram_mb: Option<u32>,
}

/// Everything read from the `.dmp` (step 1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct DumpSummary {
    pub exception_code: String,
    pub exception_name: String,
    pub exception_address: String,
    /// For access violations: `read`, `write` or `execute` and the address touched.
    pub access: Option<String>,
    pub access_address: Option<String>,
    pub module: Option<String>,
    pub module_category: Option<ModuleCategory>,
    pub offset: Option<String>,
    pub crashing_thread: Option<u32>,
    pub stack: Vec<Frame>,
    pub modules: Vec<LoadedModule>,
    pub unloaded_modules: Vec<String>,
    /// Breakpad assertion text, if the crash was an assertion.
    pub assertion: Option<String>,
    pub os: Option<String>,
    pub cpu_count: Option<u32>,
    pub threads: u32,
    pub process_uptime_s: Option<u32>,
}

/// What FiveM itself recorded about the crash.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct FivemMeta {
    /// FiveM-style signature, e.g. `GTA5_b3258.exe+1A2B3C` (computed like FiveM's crash dialog).
    pub signature: Option<String>,
    /// The three-word name FiveM's crash dialog uses (computed; see docs/findings/crash.md).
    pub name: Option<String>,
    /// FiveM's own explanation from `citizen\crash-data.json` for that name.
    pub known_explanation: Option<String>,
    /// From `.gamelog`: `Game Running`, `Loading`, …
    pub game_state: Option<String>,
    /// From `.gamelog` `Version : 3258.0-…`.
    pub build: Option<u32>,
    /// Pack files mounted / limit (`.gamelog` `Total : 3959 / 4189`).
    pub packs_used: Option<u32>,
    pub packs_max: Option<u32>,
    pub has_gamelog: bool,
    /// GPU name from FiveM's crashometry (only when written for this session).
    pub gpu: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct WinEvent {
    /// `Application` or `System`.
    pub log: String,
    pub id: u32,
    pub provider: String,
    pub at: f64,
    /// Short, already-filtered description (faulting app/module, or the TDR driver).
    pub summary: String,
}

/// One piece of evidence a KB rule matched on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Evidence {
    /// `module`, `exception_code`, `log`, `fivem_name`, `loaded_module`, `event`, `memory`, `gamelog`, `mod_change`.
    pub kind: String,
    /// What was found, e.g. `nvwgf2umx.dll` or the matching log line.
    pub detail: String,
}

/// Localised text carried by a KB entry, so new rules work without an app update.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct KbText {
    pub title: String,
    pub cause: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct KbMatch {
    pub kb_id: String,
    pub cause_key: String,
    pub en: KbText,
    pub ar: KbText,
    pub fix_ids: Vec<String>,
    pub confidence: Confidence,
    pub evidence: Vec<Evidence>,
}

/// Where the player was and what was active when it crashed (step 4).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct CrashContext {
    pub server_key: Option<String>,
    pub server_name: Option<String>,
    pub endpoint: Option<String>,
    pub profile_id: Option<String>,
    pub mods: Vec<String>,
    pub vram_mb: Option<u32>,
    /// Minutes between the last mod change and the crash.
    pub minutes_since_mod_change: Option<u32>,
    /// `live` = seen by the running app; `history` = found by the initial scan (no live context).
    pub source: String,
}

/// A row of the timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct CrashSummary {
    pub id: String,
    pub at: f64,
    pub signature: String,
    pub short_signature: String,
    pub exception_code: String,
    pub module: Option<String>,
    pub offset: Option<String>,
    pub build: Option<u32>,
    pub fivem_name: Option<String>,
    pub server_key: Option<String>,
    pub server_name: Option<String>,
    pub kb_id: Option<String>,
    pub confidence: Confidence,
    pub summary: String,
    /// Localised KB title (`kb_id` set), so the timeline reads in the UI language.
    pub title_en: Option<String>,
    pub title_ar: Option<String>,
    /// Other crashes with the same signature.
    pub same_signature: u32,
}

/// The full report (`get(id)`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct CrashReport {
    pub id: String,
    pub at: f64,
    pub dump_file: String,
    pub dump_size: f64,
    pub dump_exists: bool,
    pub signature: String,
    pub short_signature: String,
    pub confidence: Confidence,
    pub summary: String,
    pub primary: Option<KbMatch>,
    /// Other rules that matched, weaker than `primary`.
    pub also: Vec<KbMatch>,
    pub dump: Option<DumpSummary>,
    /// Why the dump could not be read, when it could not.
    pub dump_error: Option<String>,
    pub fivem: FivemMeta,
    pub memory: MemoryState,
    pub context: CrashContext,
    pub events: Vec<WinEvent>,
    /// Name of the CitizenFX log the tail came from, `None` when no log covers the crash.
    pub log_file: Option<String>,
    pub log_tail: Vec<String>,
    pub patterns: Vec<Pattern>,
    pub analyzer_version: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PatternFactor {
    Mod,
    Server,
    Profile,
    Build,
}

/// "Crashes happen a lot more with X" (step 5).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Pattern {
    pub factor: PatternFactor,
    pub value: String,
    pub label: Option<String>,
    pub crashes_with: u32,
    pub sessions_with: u32,
    pub crashes_without: u32,
    pub sessions_without: u32,
    /// crashes per session with the factor / without it.
    pub rate_with: f64,
    pub rate_without: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum CrashRange {
    Day,
    Week,
    Month,
    Quarter,
    All,
}

impl CrashRange {
    /// Lower bound in Unix ms, `None` = everything.
    pub fn since(self, now_ms: i64) -> Option<i64> {
        const DAY: i64 = 86_400_000;
        match self {
            CrashRange::Day => Some(now_ms - DAY),
            CrashRange::Week => Some(now_ms - 7 * DAY),
            CrashRange::Month => Some(now_ms - 30 * DAY),
            CrashRange::Quarter => Some(now_ms - 90 * DAY),
            CrashRange::All => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct CrashStatus {
    /// The watched folder exists and the watcher runs.
    pub watching: bool,
    pub crashes_dir_found: bool,
    pub initial_scan_done: bool,
    pub total: u32,
    pub kb_entries: u32,
    pub kb_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ExportResult {
    pub path: String,
    pub bytes: f64,
    pub included_dump: bool,
}
