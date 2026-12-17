//! `settings/perf.json` (SYSTEM.md 1.9).

use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct PerfSettings {
    /// Session tweaks (power plan, standby purge, priority, close apps) applied at PLAY and
    /// reverted when the game exits.
    pub session_tweaks: Vec<String>,
    /// Process names `proc.close_apps` closes (e.g. `Discord.exe`). Never system processes.
    pub close_apps: Vec<String>,
    /// Re-start the closed apps after the game exits.
    pub relaunch_closed_apps: bool,
    /// Start live monitoring (sensors + PresentMon) when the game starts.
    pub auto_live: bool,
    /// Show the overlay automatically while the game runs.
    pub overlay_auto: bool,
    /// Global hotkeys, `MODIFIER+KEY` (global-hotkey syntax).
    pub hotkey_overlay: String,
    pub hotkey_benchmark: String,
    /// Label of the spot the benchmark is taken at (fair comparison needs the same spot).
    pub benchmark_scene: String,
    /// Benchmarks further apart than this are not compared ("same time, roughly").
    pub fair_window_minutes: u32,
    /// Auto-tune target: 1 % low FPS.
    pub autotune_target_low1: u32,
}

impl Default for PerfSettings {
    fn default() -> Self {
        PerfSettings {
            session_tweaks: Vec::new(),
            close_apps: Vec::new(),
            relaunch_closed_apps: true,
            auto_live: true,
            overlay_auto: false,
            hotkey_overlay: "Ctrl+Shift+F10".into(),
            hotkey_benchmark: "Ctrl+Shift+F11".into(),
            benchmark_scene: "Legion Square".into(),
            fair_window_minutes: 120,
            autotune_target_low1: 60,
        }
    }
}

impl l911_core::SectionSettings for PerfSettings {
    const SECTION: &'static str = "perf";
    const VERSION: u32 = 1;
}
