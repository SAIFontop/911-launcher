//! SYSTEM.md 2.6 test: PresentMon CSV (real sample) → correct numbers.
//!
//! The samples were produced by the pinned PresentMon 2.6.1 replaying Intel's recorded ETW trace
//! `Tests/Gold/test_case_5.etl` (default columns, `--v2_metrics`, `--v1_metrics`). The expected values
//! were computed independently (Python `csv` + the same definitions: avg = 1000·n/Σft, 1 % low =
//! 1000/P99 nearest-rank, frames of `PresentBench.exe` on its main swap chain).

use l911_perf::benchmark::summarize;
use l911_perf::presentmon::{parse_all, per_second};
use l911_perf::stats::frame_stats;

fn load(name: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name)).unwrap()
}

fn close(a: f32, b: f64, tol: f64) -> bool {
    (a as f64 - b).abs() <= tol
}

#[test]
fn default_columns() {
    let frames = parse_all(&load("presentmon-2.6.1-default.csv"), Some("PresentBench.exe"));
    assert_eq!(frames.len(), 258);
    let s = frame_stats(&frames.iter().map(|f| f.frametime_ms).collect::<Vec<_>>());
    assert!(close(s.avg_fps, 88.8859, 1e-3), "{s:?}");
    assert!(close(s.low1, 82.4280, 1e-3), "{s:?}");
    assert!(close(s.low01, 82.3581, 1e-3), "{s:?}");
    assert!(close(s.frametime_avg_ms, 11.25038, 1e-4), "{s:?}");
    assert!(close(s.frametime_stddev_ms, 0.40914, 1e-4), "{s:?}");
    assert!(close(s.frametime_p99_ms, 12.1318, 1e-4), "{s:?}");
    let secs: Vec<u32> = per_second(&frames).iter().map(|s| s.frames).collect();
    assert_eq!(secs, vec![88, 89, 81]);
}

#[test]
fn v2_metrics_columns() {
    let frames = parse_all(&load("presentmon-2.6.1-v2.csv"), Some("presentbench.exe"));
    assert_eq!(frames.len(), 258);
    let s = frame_stats(&frames.iter().map(|f| f.frametime_ms).collect::<Vec<_>>());
    assert!(close(s.avg_fps, 88.8861, 1e-3), "{s:?}");
    assert!(close(s.low1, 82.7027, 1e-3), "{s:?}");
    assert!(close(s.low01, 82.2044, 1e-3), "{s:?}");
    assert!(close(s.frametime_stddev_ms, 0.38055, 1e-4), "{s:?}");
}

#[test]
fn v1_metrics_columns_in_seconds() {
    let frames = parse_all(&load("presentmon-2.6.1-v1.csv"), Some("PresentBench.exe"));
    assert_eq!(frames.len(), 259);
    let s = frame_stats(&frames.iter().map(|f| f.frametime_ms).collect::<Vec<_>>());
    assert!(close(s.avg_fps, 88.8934, 1e-3), "{s:?}");
    assert!(close(s.low1, 82.4280, 1e-3), "{s:?}");
    let secs: Vec<u32> = per_second(&frames).iter().map(|s| s.frames).collect();
    assert_eq!(secs, vec![88, 89, 82]);
}

#[test]
fn other_processes_are_ignored_and_summary_matches() {
    let text = load("presentmon-2.6.1-default.csv");
    let rows = text.lines().skip(1).filter(|l| !l.trim().is_empty()).count();
    assert!(rows > 258, "other processes are in the trace too ({rows} rows)");
    let frames = parse_all(&load("presentmon-2.6.1-default.csv"), Some("PresentBench.exe"));
    let b = summarize(&frames, "trace", Some(70.0), None);
    assert_eq!(b.duration_s, 3);
    assert_eq!(b.fps.len(), 3);
    assert!(close(b.stats.avg_fps, 88.8859, 1e-3));
    assert_eq!(b.scene, "trace");
}
