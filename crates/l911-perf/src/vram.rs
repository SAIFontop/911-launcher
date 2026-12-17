//! VRAM estimate for a `gta5_settings.xml` (SYSTEM.md 2.6 "حساب الـ VRAM"), quality presets and
//! the VRAM guard.
//!
//! The table works like the game's own VRAM meter: fixed costs per setting level, plus render-target
//! costs that scale with the resolution. Numbers are **estimates** (MB at 1920×1080) and are corrected by a
//! learnt factor: observed NVML usage while playing ÷ estimate (see [`learn_factor`]).
//! If `schemas/gta5_settings.json` (files section) carries `vram_mb` arrays, they replace these rows.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::gta_settings::GtaSettings;

const BASE_PIXELS: f64 = 1920.0 * 1080.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Row {
    pub key: String,
    /// MB per level; the level is the setting value (MSAA-like keys use [`msaa_index`]).
    pub mb: Vec<f64>,
    /// Multiply by (pixels / 1080p).
    pub scales_with_resolution: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VramTable {
    pub base_mb: f64,
    /// Render targets at 1080p without MSAA.
    pub targets_mb: f64,
    pub rows: Vec<Row>,
}

fn row(key: &str, mb: &[f64], res: bool) -> Row {
    Row { key: key.into(), mb: mb.to_vec(), scales_with_resolution: res }
}

impl Default for VramTable {
    fn default() -> Self {
        VramTable {
            base_mb: 600.0,
            targets_mb: 260.0,
            rows: vec![
                row("TextureQuality", &[400.0, 900.0, 1700.0], false),
                row("ShaderQuality", &[80.0, 150.0, 230.0], false),
                row("ShadowQuality", &[40.0, 90.0, 180.0], false),
                row("ReflectionQuality", &[30.0, 70.0, 130.0, 200.0], false),
                row("ReflectionMSAA", &[0.0, 20.0, 40.0, 80.0], false),
                row("WaterQuality", &[20.0, 40.0, 60.0], false),
                row("ParticleQuality", &[20.0, 40.0, 70.0], false),
                row("GrassQuality", &[10.0, 30.0, 60.0, 90.0], false),
                row("PostFX", &[20.0, 50.0, 90.0, 120.0], true),
                row("SSAO", &[0.0, 20.0, 40.0], true),
                // MSAA 0/2/4/8 → extra copies of the render targets.
                row("MSAA", &[0.0, 260.0, 520.0, 1040.0], true),
            ],
        }
    }
}

impl VramTable {
    /// Replaces rows with `{"<Key>": {"vram_mb": [..], "scales_with_resolution": bool}}` entries of a
    /// schema file; keys without `vram_mb` keep the built-in row.
    pub fn with_schema(mut self, schema: &serde_json::Value) -> Self {
        let keys = schema.get("keys").unwrap_or(schema);
        for r in &mut self.rows {
            if let Some(mb) = keys.get(&r.key).and_then(|k| k.get("vram_mb")).and_then(|v| v.as_array()) {
                let mb: Vec<f64> = mb.iter().filter_map(|x| x.as_f64()).collect();
                if !mb.is_empty() {
                    r.mb = mb;
                }
            }
        }
        self
    }
}

/// Index into a 0/2/4/8 table for MSAA-style values.
pub fn msaa_index(v: i64) -> usize {
    match v {
        i64::MIN..=0 => 0,
        1..=2 => 1,
        3..=4 => 2,
        _ => 3,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct VramPart {
    pub key: String,
    pub mb: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct VramEstimate {
    /// Table estimate × learnt factor.
    pub total_mb: u32,
    /// Table estimate before learning.
    pub raw_mb: u32,
    pub factor: f32,
    pub parts: Vec<VramPart>,
    pub budget_mb: Option<u32>,
    /// `total / budget` in percent.
    pub usage_pct: Option<f32>,
}

pub fn estimate(table: &VramTable, s: &GtaSettings, factor: f64, budget_mb: Option<u32>) -> VramEstimate {
    let w = s.get_f64("ScreenWidth").unwrap_or(1920.0);
    let h = s.get_f64("ScreenHeight").unwrap_or(1080.0);
    let res = (w * h / BASE_PIXELS).max(0.1);
    let mut parts = vec![
        VramPart { key: "base".into(), mb: table.base_mb as u32 },
        VramPart { key: "render_targets".into(), mb: (table.targets_mb * res) as u32 },
    ];
    for r in &table.rows {
        let v = s.get_i(&r.key).unwrap_or(0);
        let idx = if r.key.contains("MSAA") { msaa_index(v) } else { v.max(0) as usize };
        let mut mb = r.mb.get(idx.min(r.mb.len().saturating_sub(1))).copied().unwrap_or(0.0);
        if r.scales_with_resolution {
            mb *= res;
        }
        parts.push(VramPart { key: r.key.clone(), mb: mb as u32 });
    }
    // Extended distance scaling + LOD keep more geometry resident.
    let lod = s.get_f64("MaxLodScale").unwrap_or(0.0) * 300.0 + s.get_f64("LodScale").unwrap_or(1.0) * 100.0;
    parts.push(VramPart { key: "lod".into(), mb: lod as u32 });
    let raw: u32 = parts.iter().map(|p| p.mb).sum();
    let total = (raw as f64 * factor).round() as u32;
    VramEstimate {
        total_mb: total,
        raw_mb: raw,
        factor: factor as f32,
        parts,
        budget_mb,
        usage_pct: budget_mb.filter(|b| *b > 0).map(|b| total as f32 / b as f32 * 100.0),
    }
}

/// Learnt correction from `(estimate_mb, observed_mb)` pairs: median ratio, clamped to 0.5–2.0.
/// Pairs with an observation under 256 MB are ignored (game not loaded yet).
pub fn learn_factor(pairs: &[(u32, u32)]) -> f64 {
    let mut r: Vec<f64> = pairs
        .iter()
        .filter(|(e, o)| *e > 0 && *o >= 256)
        .map(|(e, o)| *o as f64 / *e as f64)
        .collect();
    if r.is_empty() {
        return 1.0;
    }
    r.sort_by(|a, b| a.total_cmp(b));
    let m = if r.len() % 2 == 1 { r[r.len() / 2] } else { (r[r.len() / 2 - 1] + r[r.len() / 2]) / 2.0 };
    m.clamp(0.5, 2.0)
}

/// Order in which the guard lowers settings: biggest VRAM saving per step first.
pub const GUARD_ORDER: &[&str] = &["TextureQuality", "MSAA", "ReflectionMSAA", "ShadowQuality", "ReflectionQuality", "MaxLodScale"];

/// Changes that bring the estimate under `limit_pct` of `budget_mb`, lowering one step at a time
/// in [`GUARD_ORDER`]. Empty if it already fits.
pub fn guard_changes(table: &VramTable, s: &GtaSettings, factor: f64, budget_mb: u32, limit_pct: f32) -> BTreeMap<String, f64> {
    let mut cur = s.clone();
    let mut changes = BTreeMap::new();
    for _ in 0..32 {
        let e = estimate(table, &cur, factor, Some(budget_mb));
        if e.usage_pct.unwrap_or(0.0) <= limit_pct {
            break;
        }
        let mut lowered = false;
        for key in GUARD_ORDER {
            let Some(v) = cur.get_f64(key) else { continue };
            let next = match *key {
                "MSAA" | "ReflectionMSAA" => match v as i64 {
                    8 => Some(4.0),
                    4 => Some(2.0),
                    2 => Some(0.0),
                    _ => None,
                },
                "MaxLodScale" => (v > 0.0).then_some(0.0),
                _ => (v >= 1.0).then(|| (v - 1.0).floor()),
            };
            if let Some(n) = next {
                cur.values.insert(key.to_string(), crate::gta_settings::format_value(&cur.values[*key], n));
                changes.insert(key.to_string(), n);
                lowered = true;
                break;
            }
        }
        if !lowered {
            break;
        }
    }
    changes
}

/// Quality presets of `game.preset_*`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    Low,
    Medium,
    High,
    Ultra,
}

impl Preset {
    pub const ALL: [Preset; 4] = [Preset::Low, Preset::Medium, Preset::High, Preset::Ultra];

    pub fn id(self) -> &'static str {
        match self {
            Preset::Low => "low",
            Preset::Medium => "medium",
            Preset::High => "high",
            Preset::Ultra => "ultra",
        }
    }

    /// Preset that fits a card with `vram_mb` (the starting point of auto-tune).
    pub fn for_vram(vram_mb: u32) -> Preset {
        match vram_mb {
            0..=3071 => Preset::Low,
            3072..=5119 => Preset::Medium,
            5120..=10239 => Preset::High,
            _ => Preset::Ultra,
        }
    }

    pub fn values(self) -> BTreeMap<String, f64> {
        let v: &[(&str, f64)] = match self {
            Preset::Low => &[
                ("TextureQuality", 0.0), ("ShaderQuality", 0.0), ("ShadowQuality", 0.0), ("ReflectionQuality", 0.0),
                ("ReflectionMSAA", 0.0), ("WaterQuality", 0.0), ("ParticleQuality", 0.0), ("GrassQuality", 0.0),
                ("PostFX", 0.0), ("MSAA", 0.0), ("SSAO", 0.0), ("Tessellation", 0.0), ("Shadow_SoftShadows", 0.0),
                ("AnisotropicFiltering", 4.0), ("LodScale", 0.5), ("MaxLodScale", 0.0),
            ],
            Preset::Medium => &[
                ("TextureQuality", 1.0), ("ShaderQuality", 1.0), ("ShadowQuality", 1.0), ("ReflectionQuality", 1.0),
                ("ReflectionMSAA", 0.0), ("WaterQuality", 1.0), ("ParticleQuality", 1.0), ("GrassQuality", 1.0),
                ("PostFX", 1.0), ("MSAA", 0.0), ("SSAO", 1.0), ("Tessellation", 1.0), ("Shadow_SoftShadows", 1.0),
                ("AnisotropicFiltering", 8.0), ("LodScale", 0.8), ("MaxLodScale", 0.0),
            ],
            Preset::High => &[
                ("TextureQuality", 2.0), ("ShaderQuality", 2.0), ("ShadowQuality", 2.0), ("ReflectionQuality", 2.0),
                ("ReflectionMSAA", 2.0), ("WaterQuality", 2.0), ("ParticleQuality", 2.0), ("GrassQuality", 2.0),
                ("PostFX", 2.0), ("MSAA", 0.0), ("SSAO", 2.0), ("Tessellation", 2.0), ("Shadow_SoftShadows", 3.0),
                ("AnisotropicFiltering", 16.0), ("LodScale", 1.0), ("MaxLodScale", 0.3),
            ],
            Preset::Ultra => &[
                ("TextureQuality", 2.0), ("ShaderQuality", 2.0), ("ShadowQuality", 2.0), ("ReflectionQuality", 3.0),
                ("ReflectionMSAA", 4.0), ("WaterQuality", 2.0), ("ParticleQuality", 2.0), ("GrassQuality", 3.0),
                ("PostFX", 3.0), ("MSAA", 2.0), ("SSAO", 2.0), ("Tessellation", 3.0), ("Shadow_SoftShadows", 4.0),
                ("AnisotropicFiltering", 16.0), ("LodScale", 1.0), ("MaxLodScale", 0.6),
            ],
        };
        v.iter().map(|(k, x)| (k.to_string(), *x)).collect()
    }

    /// Preset values adjusted to the card: the VRAM guard applied on top of the preset.
    pub fn for_card(self, table: &VramTable, current: &GtaSettings, factor: f64, vram_mb: Option<u32>) -> BTreeMap<String, f64> {
        let mut v = self.values();
        if let Some(budget) = vram_mb {
            let mut s = current.clone();
            for (k, x) in &v {
                if let Some(prev) = s.values.get(k).cloned() {
                    s.values.insert(k.clone(), crate::gta_settings::format_value(&prev, *x));
                }
            }
            v.extend(guard_changes(table, &s, factor, budget, 90.0));
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gta_settings::{GtaSettings, SAMPLE};

    #[test]
    fn estimate_scales_and_learns() {
        let t = VramTable::default();
        let s = GtaSettings::parse(SAMPLE);
        let e = estimate(&t, &s, 1.0, Some(8188));
        assert!(e.total_mb > 1500 && e.total_mb < 3000, "{e:?}");
        let e2 = estimate(&t, &s, 1.25, Some(8188));
        assert_eq!(e2.raw_mb, e.raw_mb);
        assert_eq!(e2.total_mb, (e.raw_mb as f64 * 1.25).round() as u32);
        // 4K costs more than 1080p
        let mut k4 = s.clone();
        k4.values.insert("ScreenWidth".into(), "3840".into());
        k4.values.insert("ScreenHeight".into(), "2160".into());
        assert!(estimate(&t, &k4, 1.0, None).total_mb > e.total_mb);
        assert_eq!(learn_factor(&[]), 1.0);
        assert_eq!(learn_factor(&[(2000, 2400), (2000, 2600), (2000, 100)]), 1.25);
        assert_eq!(learn_factor(&[(1000, 9000)]), 2.0);
    }

    #[test]
    fn guard_lowers_textures_first() {
        let t = VramTable::default();
        let mut s = GtaSettings::parse(SAMPLE);
        for (k, v) in Preset::Ultra.values() {
            let prev = s.values[&k].clone();
            s.values.insert(k, crate::gta_settings::format_value(&prev, v));
        }
        let ch = guard_changes(&t, &s, 1.0, 3000, 90.0);
        assert_eq!(ch.get("TextureQuality"), Some(&0.0), "{ch:?}");
        assert!(guard_changes(&t, &s, 1.0, 16000, 90.0).is_empty());
        assert_eq!(Preset::for_vram(8188), Preset::High);
        assert_eq!(Preset::for_vram(2048), Preset::Low);
        let card = Preset::Ultra.for_card(&t, &s, 1.0, Some(3000));
        assert_eq!(card["TextureQuality"], 0.0);
    }

    #[test]
    fn schema_rows_override() {
        let t = VramTable::default().with_schema(&serde_json::json!({ "keys": { "TextureQuality": { "vram_mb": [1, 2, 3] } } }));
        assert_eq!(t.rows[0].mb, vec![1.0, 2.0, 3.0]);
    }
}
