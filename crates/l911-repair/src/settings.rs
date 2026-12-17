//! `settings/repair.json` (SYSTEM.md 1.9).

use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct RepairSettings {
    /// Light-level cache (`cache`, `server-cache*`) above this → `cache.size` warns and preflight may clean.
    pub cache_limit_mb: u64,
    /// Everything that a full clean removes, above this → `cache.size` suggests the full clean (full scan).
    pub full_cache_limit_gb: u64,
    /// Preflight step 6: clean the light cache automatically before PLAY when over the limit.
    /// Off by default: the cache is not backed up, so deleting it needs a user decision.
    pub preflight_auto_clean: bool,
    pub disk_warn_gb: u64,
    pub disk_error_gb: u64,
    pub gpu_driver_max_age_days: u32,
    /// Run the light scan when the app starts (result goes to the READY panel).
    pub scan_on_start: bool,
}

impl Default for RepairSettings {
    fn default() -> Self {
        RepairSettings {
            cache_limit_mb: 2048,
            full_cache_limit_gb: 30,
            preflight_auto_clean: false,
            disk_warn_gb: 20,
            disk_error_gb: 5,
            gpu_driver_max_age_days: 365,
            scan_on_start: true,
        }
    }
}

impl l911_core::SectionSettings for RepairSettings {
    const SECTION: &'static str = "repair";
    const VERSION: u32 = 1;
}
