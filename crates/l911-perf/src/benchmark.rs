//! 60-second benchmark (SYSTEM.md 2.6 "الاختبار المعياري") and the fair-comparison rules.
//!
//! Fair = same scene label, same server, taken within `fair_window_minutes` of each other.
//! A difference under 3 % (average FPS and 1 % low) counts as "no difference".

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::db::{BenchmarkRow, BenchmarkSamples};
use crate::presentmon::{per_second, Frame};
use crate::stats::{frame_stats, pct_change};

pub const DURATION_S: u32 = 60;
/// Below this, a change is noise (SYSTEM.md 2.6).
pub const NO_DIFFERENCE_PCT: f32 = 3.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Better,
    Worse,
    NoDifference,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum UnfairReason {
    DifferentScene,
    DifferentServer,
    TooFarApart,
    TooFewFrames,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Comparison {
    pub before_id: i64,
    pub after_id: i64,
    pub fair: bool,
    pub reasons: Vec<UnfairReason>,
    pub avg_fps_pct: Option<f32>,
    pub low1_pct: Option<f32>,
    pub low01_pct: Option<f32>,
    pub verdict: Verdict,
}

/// Minimum frames for a usable run (≈ 10 FPS for 60 s).
pub const MIN_FRAMES: u32 = 600;

pub fn compare(before: &BenchmarkRow, after: &BenchmarkRow, fair_window_minutes: u32) -> Comparison {
    let mut reasons = Vec::new();
    if !before.samples.scene.eq_ignore_ascii_case(&after.samples.scene) {
        reasons.push(UnfairReason::DifferentScene);
    }
    if before.server_key != after.server_key {
        reasons.push(UnfairReason::DifferentServer);
    }
    if (after.at - before.at).unsigned_abs() > fair_window_minutes as u64 * 60_000 {
        reasons.push(UnfairReason::TooFarApart);
    }
    if before.samples.stats.frames < MIN_FRAMES || after.samples.stats.frames < MIN_FRAMES {
        reasons.push(UnfairReason::TooFewFrames);
    }
    let avg = pct_change(before.avg_fps, after.avg_fps);
    let low1 = pct_change(before.low1, after.low1);
    let low01 = pct_change(before.low01, after.low01);
    // The verdict follows the average and the 1 % low together; mixed or small → no difference.
    let verdict = match (avg, low1) {
        (Some(a), Some(l)) if a >= NO_DIFFERENCE_PCT && l > -NO_DIFFERENCE_PCT => Verdict::Better,
        (Some(a), Some(l)) if l >= NO_DIFFERENCE_PCT && a > -NO_DIFFERENCE_PCT => Verdict::Better,
        (Some(a), Some(l)) if a <= -NO_DIFFERENCE_PCT && l < NO_DIFFERENCE_PCT => Verdict::Worse,
        (Some(a), Some(l)) if l <= -NO_DIFFERENCE_PCT && a < NO_DIFFERENCE_PCT => Verdict::Worse,
        _ => Verdict::NoDifference,
    };
    Comparison { before_id: before.id, after_id: after.id, fair: reasons.is_empty(), reasons, avg_fps_pct: avg, low1_pct: low1, low01_pct: low01, verdict }
}

/// Picks the latest earlier benchmark that is a fair baseline for `after` (same scene and server,
/// within the window), else `None`.
pub fn fair_baseline<'a>(after: &BenchmarkRow, history: &'a [BenchmarkRow], fair_window_minutes: u32) -> Option<&'a BenchmarkRow> {
    history
        .iter()
        .filter(|b| b.id != after.id && b.at <= after.at)
        .filter(|b| compare(b, after, fair_window_minutes).fair)
        .max_by_key(|b| b.at)
}

/// Turns the frames of a run into what is stored.
pub fn summarize(frames: &[Frame], scene: &str, gpu_temp_max: Option<f32>, vram_max_mb: Option<u32>) -> BenchmarkSamples {
    let ft: Vec<f64> = frames.iter().map(|f| f.frametime_ms).collect();
    let secs = per_second(frames);
    BenchmarkSamples {
        fps: secs.iter().map(|s| s.avg_fps).collect(),
        frametime_ms: secs.iter().map(|s| s.frametime_avg_ms).collect(),
        stats: frame_stats(&ft),
        duration_s: secs.len() as u32,
        scene: scene.to_string(),
        gpu_temp_max,
        vram_max_mb,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::FrameStats;

    fn row(id: i64, at_min: i64, scene: &str, server: &str, avg: f32, low1: f32) -> BenchmarkRow {
        BenchmarkRow {
            id,
            at: at_min * 60_000,
            label: format!("b{id}"),
            server_key: Some(server.into()),
            profile_id: None,
            avg_fps: avg,
            low1,
            low01: low1 * 0.8,
            frametime_p99: 1000.0 / low1,
            samples: BenchmarkSamples {
                scene: scene.into(),
                stats: FrameStats { frames: 4000, avg_fps: avg, low1, ..Default::default() },
                ..Default::default()
            },
        }
    }

    #[test]
    fn verdicts_and_three_percent_rule() {
        let a = row(1, 0, "pier", "s", 80.0, 55.0);
        assert_eq!(compare(&a, &row(2, 10, "pier", "s", 82.0, 56.0), 120).verdict, Verdict::NoDifference);
        let c = compare(&a, &row(2, 10, "pier", "s", 88.0, 60.0), 120);
        assert_eq!(c.verdict, Verdict::Better);
        assert!(c.fair);
        assert!((c.avg_fps_pct.unwrap() - 10.0).abs() < 1e-4);
        assert_eq!(compare(&a, &row(2, 10, "pier", "s", 70.0, 50.0), 120).verdict, Verdict::Worse);
        // Mixed: average up, 1 % low down by more than 3 % → no claim.
        assert_eq!(compare(&a, &row(2, 10, "pier", "s", 90.0, 50.0), 120).verdict, Verdict::NoDifference);
    }

    #[test]
    fn fairness_rules() {
        let a = row(1, 0, "pier", "s", 80.0, 55.0);
        let c = compare(&a, &row(2, 500, "Beach", "t", 88.0, 60.0), 120);
        assert!(!c.fair);
        assert_eq!(c.reasons, vec![UnfairReason::DifferentScene, UnfairReason::DifferentServer, UnfairReason::TooFarApart]);
        let hist = vec![a.clone(), row(3, 5, "beach", "s", 1.0, 1.0), row(4, 50, "PIER", "s", 70.0, 50.0)];
        let after = row(5, 60, "pier", "s", 75.0, 52.0);
        assert_eq!(fair_baseline(&after, &hist, 120).map(|b| b.id), Some(4));
        assert_eq!(fair_baseline(&after, &hist, 5).map(|b| b.id), None);
    }
}
