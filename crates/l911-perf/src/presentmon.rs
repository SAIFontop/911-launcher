//! PresentMon CSV → frames → per-second statistics (SYSTEM.md 2.6 "القياس").
//!
//! Columns are found by header name, so all three layouts of the pinned PresentMon 2.6.1 work
//! (see `docs/findings/perf.md` §6):
//! - default: `TimeInMs`, `MsBetweenPresents`
//! - `--v2_metrics`: `CPUStartTime` (ms), `FrameTime`
//! - `--v1_metrics`: `TimeInSeconds`, `msBetweenPresents`
//!
//! Only frames of the target application are kept. If it has several swap chains, the one with the
//! most presents so far is the game's (menus/overlays present on others).

use std::collections::{HashMap, VecDeque};

use crate::stats::{frame_stats, FrameStats};

/// One presented frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// Capture-relative time of the present, ms.
    pub t_ms: f64,
    /// Time since the previous present, ms.
    pub frametime_ms: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum TimeUnit {
    Ms,
    Seconds,
}

#[derive(Debug, Clone)]
struct Columns {
    app: usize,
    swapchain: Option<usize>,
    time: usize,
    time_unit: TimeUnit,
    frametime: usize,
}

impl Columns {
    fn from_header(line: &str) -> Option<Columns> {
        let cols: Vec<String> = line.trim_start_matches('\u{feff}').trim().split(',').map(|c| c.trim().to_ascii_lowercase()).collect();
        let find = |names: &[&str]| names.iter().find_map(|n| cols.iter().position(|c| c == n));
        let app = find(&["application"])?;
        let frametime = find(&["msbetweenpresents", "frametime"])?;
        let (time, time_unit) = match find(&["timeinms", "cpustarttime", "cpustarttimeinms"]) {
            Some(i) => (i, TimeUnit::Ms),
            None => (find(&["timeinseconds"])?, TimeUnit::Seconds),
        };
        Some(Columns { app, swapchain: find(&["swapchainaddress"]), time, time_unit, frametime })
    }
}

/// Incremental parser: feed lines as they arrive from PresentMon's stdout.
#[derive(Debug, Default)]
pub struct CsvParser {
    cols: Option<Columns>,
    /// Lower-case process name to keep (`None` = every process).
    target: Option<String>,
    swapchain_counts: HashMap<String, u64>,
    main_swapchain: Option<String>,
    pub rows: u64,
    pub skipped: u64,
}

impl CsvParser {
    pub fn new(target: Option<&str>) -> Self {
        CsvParser { target: target.map(|t| t.to_ascii_lowercase()), ..Default::default() }
    }

    /// Returns the frame of a data row, or `None` for the header, other processes, other swap chains
    /// and rows without a frame time (`NA`).
    pub fn push_line(&mut self, line: &str) -> Option<Frame> {
        let line = line.trim_end_matches(['\r', '\n']);
        if line.trim().is_empty() {
            return None;
        }
        // A header can appear again if PresentMon restarts; always re-read it.
        if line.trim_start_matches('\u{feff}').starts_with("Application,") {
            self.cols = Columns::from_header(line);
            return None;
        }
        let cols = self.cols.as_ref()?;
        self.rows += 1;
        let f: Vec<&str> = line.split(',').collect();
        let get = |i: usize| f.get(i).map(|s| s.trim());
        let app = get(cols.app)?;
        if let Some(t) = &self.target {
            if !app.eq_ignore_ascii_case(t) {
                return None;
            }
        }
        let parse = |i: usize| get(i).and_then(|s| s.parse::<f64>().ok()).filter(|x| x.is_finite());
        let (Some(t), Some(ft)) = (parse(cols.time), parse(cols.frametime)) else {
            self.skipped += 1;
            return None;
        };
        if ft <= 0.0 {
            self.skipped += 1;
            return None;
        }
        if let Some(sc) = cols.swapchain.and_then(get) {
            let key = format!("{app}|{sc}");
            let n = {
                let c = self.swapchain_counts.entry(key.clone()).or_default();
                *c += 1;
                *c
            };
            let best = self.main_swapchain.as_ref().and_then(|m| self.swapchain_counts.get(m)).copied().unwrap_or(0);
            if n > best {
                self.main_swapchain = Some(key.clone());
            }
            if self.main_swapchain.as_deref() != Some(key.as_str()) {
                return None;
            }
        }
        let t_ms = match cols.time_unit {
            TimeUnit::Ms => t,
            TimeUnit::Seconds => t * 1000.0,
        };
        Some(Frame { t_ms, frametime_ms: ft })
    }
}

/// Parses a whole CSV text (tests, benchmark replays).
pub fn parse_all(text: &str, target: Option<&str>) -> Vec<Frame> {
    let mut p = CsvParser::new(target);
    text.lines().filter_map(|l| p.push_line(l)).collect()
}

/// Per-second numbers of the live view.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SecondStats {
    /// Frames of the last second only.
    pub second: FrameStats,
    /// Lows over the rolling window (a 1 % low needs more than one second of frames).
    pub rolling: FrameStats,
}

/// Collects frames as they arrive and turns them into one [`SecondStats`] per call of [`tick`].
#[derive(Debug)]
pub struct LiveAggregator {
    pending: Vec<f64>,
    window: VecDeque<Vec<f64>>,
    window_secs: usize,
}

impl LiveAggregator {
    /// `window_secs`: how many seconds the rolling lows cover (10 by default).
    pub fn new(window_secs: usize) -> Self {
        LiveAggregator { pending: Vec::new(), window: VecDeque::new(), window_secs: window_secs.max(1) }
    }

    pub fn push(&mut self, f: Frame) {
        self.pending.push(f.frametime_ms);
    }

    /// Closes the current second.
    pub fn tick(&mut self) -> SecondStats {
        let sec = std::mem::take(&mut self.pending);
        let second = frame_stats(&sec);
        self.window.push_back(sec);
        while self.window.len() > self.window_secs {
            self.window.pop_front();
        }
        let all: Vec<f64> = self.window.iter().flatten().copied().collect();
        SecondStats { second, rolling: frame_stats(&all) }
    }

    pub fn reset(&mut self) {
        self.pending.clear();
        self.window.clear();
    }
}

/// Splits frames into consecutive 1-second buckets by their timestamps (benchmark series).
pub fn per_second(frames: &[Frame]) -> Vec<FrameStats> {
    let Some(first) = frames.first() else { return Vec::new() };
    let mut out: Vec<Vec<f64>> = Vec::new();
    for f in frames {
        let idx = ((f.t_ms - first.t_ms) / 1000.0).floor().max(0.0) as usize;
        if out.len() <= idx {
            out.resize_with(idx + 1, Vec::new);
        }
        out[idx].push(f.frametime_ms);
    }
    out.iter().map(|v| frame_stats(v)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_variants_and_na() {
        let mut p = CsvParser::new(Some("game.exe"));
        assert!(p.push_line("\u{feff}Application,ProcessID,SwapChainAddress,TimeInMs,MsBetweenPresents").is_none());
        assert_eq!(p.push_line("game.exe,1,0xA,100.5,16.6"), Some(Frame { t_ms: 100.5, frametime_ms: 16.6 }));
        assert!(p.push_line("other.exe,2,0xB,101,5").is_none());
        assert!(p.push_line("game.exe,1,0xA,102,NA").is_none());
        assert_eq!(p.skipped, 1);
        // v1 layout in seconds
        let mut p = CsvParser::new(None);
        p.push_line("Application,ProcessID,TimeInSeconds,msBetweenPresents");
        assert_eq!(p.push_line("x.exe,1,1.5,10\r\n"), Some(Frame { t_ms: 1500.0, frametime_ms: 10.0 }));
        // garbage before a header is ignored
        let mut p = CsvParser::new(None);
        assert!(p.push_line("x.exe,1,1.5,10").is_none());
    }

    #[test]
    fn dominant_swapchain_wins() {
        let mut p = CsvParser::new(None);
        p.push_line("Application,ProcessID,SwapChainAddress,TimeInMs,MsBetweenPresents");
        assert!(p.push_line("g.exe,1,0xA,1,10").is_some());
        assert!(p.push_line("g.exe,1,0xA,2,10").is_some());
        assert!(p.push_line("g.exe,1,0xB,3,99").is_none(), "secondary swap chain");
    }

    #[test]
    fn live_window() {
        let mut a = LiveAggregator::new(2);
        for _ in 0..60 {
            a.push(Frame { t_ms: 0.0, frametime_ms: 16.0 });
        }
        let s = a.tick();
        assert_eq!(s.second.frames, 60);
        for _ in 0..30 {
            a.push(Frame { t_ms: 0.0, frametime_ms: 33.0 });
        }
        let s = a.tick();
        assert_eq!(s.second.frames, 30);
        assert_eq!(s.rolling.frames, 90);
        let s = a.tick();
        assert_eq!(s.second.frames, 0);
        assert_eq!(s.rolling.frames, 30, "window keeps 2 seconds");
    }
}
