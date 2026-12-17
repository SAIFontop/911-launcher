//! Frame statistics shared by the live view and the benchmark.
//!
//! Definitions (the same everywhere in the app, and in the UI tooltips):
//! - **average FPS** = frames / total frame time (`1000·n / Σft`), not the mean of per-frame FPS;
//! - **1 % low** = `1000 / P99(frame time)`, **0.1 % low** = `1000 / P99.9(frame time)` — the FPS at the
//!   99th / 99.9th percentile frame time, nearest-rank percentile;
//! - **deviation** = population standard deviation of the frame times, in ms.

use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct FrameStats {
    pub frames: u32,
    pub avg_fps: f32,
    pub low1: f32,
    pub low01: f32,
    pub frametime_avg_ms: f32,
    pub frametime_p99_ms: f32,
    pub frametime_stddev_ms: f32,
}

/// Nearest-rank percentile (`p` in 0..=100) of an ascending slice.
pub fn percentile_sorted(sorted: &[f64], p: f64) -> Option<f64> {
    if sorted.is_empty() {
        return None;
    }
    let rank = ((p / 100.0) * sorted.len() as f64).ceil() as usize;
    Some(sorted[rank.clamp(1, sorted.len()) - 1])
}

/// Statistics of a set of frame times in milliseconds. Non-finite or non-positive values are ignored.
pub fn frame_stats(frametimes_ms: &[f64]) -> FrameStats {
    let mut v: Vec<f64> = frametimes_ms.iter().copied().filter(|x| x.is_finite() && *x > 0.0).collect();
    if v.is_empty() {
        return FrameStats::default();
    }
    v.sort_by(|a, b| a.total_cmp(b));
    let n = v.len() as f64;
    let sum: f64 = v.iter().sum();
    let mean = sum / n;
    let var = v.iter().map(|x| (x - mean) * (x - mean)).sum::<f64>() / n;
    let p99 = percentile_sorted(&v, 99.0).unwrap_or(mean);
    let p999 = percentile_sorted(&v, 99.9).unwrap_or(mean);
    FrameStats {
        frames: v.len() as u32,
        avg_fps: (1000.0 * n / sum) as f32,
        low1: (1000.0 / p99) as f32,
        low01: (1000.0 / p999) as f32,
        frametime_avg_ms: mean as f32,
        frametime_p99_ms: p99 as f32,
        frametime_stddev_ms: var.sqrt() as f32,
    }
}

/// Relative change `(b - a) / a` in percent; `None` when `a` is not positive.
pub fn pct_change(a: f32, b: f32) -> Option<f32> {
    (a > 0.0).then(|| (b - a) / a * 100.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constant_frames() {
        let s = frame_stats(&[10.0; 100]);
        assert_eq!(s.frames, 100);
        assert!((s.avg_fps - 100.0).abs() < 1e-3);
        assert!((s.low1 - 100.0).abs() < 1e-3);
        assert_eq!(s.frametime_stddev_ms, 0.0);
    }

    #[test]
    fn lows_follow_the_slow_tail() {
        // 990 frames at 10 ms, 10 at 50 ms: P99 = 10 ms (rank 990), P99.9 = 50 ms (rank 999).
        let mut v = vec![10.0; 990];
        v.extend([50.0; 10]);
        let s = frame_stats(&v);
        assert!((s.low1 - 100.0).abs() < 1e-3, "{s:?}");
        assert!((s.low01 - 20.0).abs() < 1e-3, "{s:?}");
        // avg = 1000·1000 / (9900 + 500)
        assert!((s.avg_fps - 96.153_85).abs() < 1e-3, "{s:?}");
        // 11 frames at 50 ms → P99 lands on 50 ms.
        v.push(50.0);
        assert!((frame_stats(&v).low1 - 20.0).abs() < 1e-3);
    }

    #[test]
    fn ignores_garbage_and_empty() {
        assert_eq!(frame_stats(&[]), FrameStats::default());
        let s = frame_stats(&[f64::NAN, -1.0, 0.0, 20.0]);
        assert_eq!(s.frames, 1);
        assert!((s.avg_fps - 50.0).abs() < 1e-3);
        assert_eq!(pct_change(0.0, 5.0), None);
        assert_eq!(pct_change(100.0, 103.0), Some(3.0));
    }
}
