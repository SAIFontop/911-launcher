//! Live measurement (SYSTEM.md 2.6 "القياس"): a 1-second ticker joins PresentMon frames and sensor
//! readings into a [`LiveSample`], keeps the last two minutes, emits `perf://sample` to the UI and
//! publishes `PerfSample` on the core bus while the game is being captured.
//!
//! PresentMon CSV arrives on `\\.\pipe\l911-presentmon-<our pid>` (we create it; the elevated helper
//! connects and writes). See `crates/l911-helper/src/presentmon.rs`.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::presentmon::{CsvParser, Frame, LiveAggregator};
use crate::sensors::SensorReading;

/// Seconds of history kept for the chart and for late-opening windows.
pub const HISTORY_S: usize = 120;
/// Seconds of frames the rolling 1 % / 0.1 % lows cover.
pub const LOW_WINDOW_S: usize = 10;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct LiveSample {
    pub at: i64,
    /// `None` when no frames were captured in this second.
    pub fps: Option<f32>,
    pub low1: Option<f32>,
    pub low01: Option<f32>,
    pub frametime_ms: Option<f32>,
    pub frametime_p99_ms: Option<f32>,
    pub frames: u32,
    /// Frame times of this second (ms), for the frame-time chart. At most 400.
    pub frametimes: Vec<f32>,
    pub sensors: SensorReading,
    pub capturing: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct CaptureState {
    pub capturing: bool,
    pub process_name: Option<String>,
    /// Last capture error (e.g. UAC declined, PresentMon refused), shown in the UI.
    pub error: Option<String>,
}

/// Where frames go: the live aggregator and, during a benchmark, the benchmark's buffer.
#[derive(Debug)]
pub struct FrameSink {
    pub agg: LiveAggregator,
    pub second: Vec<f32>,
    pub bench: Option<Vec<Frame>>,
    pub total_frames: u64,
}

impl Default for FrameSink {
    fn default() -> Self {
        FrameSink { agg: LiveAggregator::new(LOW_WINDOW_S), second: Vec::new(), bench: None, total_frames: 0 }
    }
}

impl FrameSink {
    pub fn push(&mut self, f: Frame) {
        self.agg.push(f);
        if self.second.len() < 400 {
            self.second.push(f.frametime_ms as f32);
        }
        if let Some(b) = self.bench.as_mut() {
            b.push(f);
        }
        self.total_frames += 1;
    }

    /// Closes one second and builds its sample (sensors filled by the caller).
    pub fn tick(&mut self, at: i64, sensors: SensorReading, capturing: bool) -> LiveSample {
        let s = self.agg.tick();
        let frametimes = std::mem::take(&mut self.second);
        let has = s.second.frames > 0;
        let opt = |v: f32| has.then_some(v);
        LiveSample {
            at,
            fps: opt(s.second.avg_fps),
            low1: has.then_some(s.rolling.low1),
            low01: has.then_some(s.rolling.low01),
            frametime_ms: opt(s.second.frametime_avg_ms),
            frametime_p99_ms: has.then_some(s.rolling.frametime_p99_ms),
            frames: s.second.frames,
            frametimes,
            sensors,
            capturing,
        }
    }
}

/// Shared live state.
#[derive(Default)]
pub struct Live {
    pub sink: Arc<Mutex<FrameSink>>,
    pub history: Mutex<VecDeque<LiveSample>>,
    pub capture: Mutex<CaptureState>,
    pub ticker: Mutex<Option<tokio::task::JoinHandle<()>>>,
    pub reader: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl Live {
    pub fn is_running(&self) -> bool {
        self.ticker.lock().expect("live").as_ref().is_some_and(|h| !h.is_finished())
    }

    pub fn push_history(&self, s: LiveSample) {
        let mut h = self.history.lock().expect("live");
        h.push_back(s);
        while h.len() > HISTORY_S {
            h.pop_front();
        }
    }

    pub fn history(&self) -> Vec<LiveSample> {
        self.history.lock().expect("live").iter().cloned().collect()
    }

    pub fn last(&self) -> Option<LiveSample> {
        self.history.lock().expect("live").back().cloned()
    }
}

/// Feeds CSV lines into `sink` (shared by the pipe reader and the tests).
pub fn feed_lines(parser: &mut CsvParser, sink: &Mutex<FrameSink>, lines: &str) {
    let mut s = sink.lock().expect("sink");
    for line in lines.lines() {
        if let Some(f) = parser.push_line(line) {
            s.push(f);
        }
    }
}

/// Creates our data pipe and reads PresentMon CSV from it until the helper disconnects.
#[cfg(windows)]
pub fn spawn_pipe_reader(sink: Arc<Mutex<FrameSink>>, target: String) -> std::io::Result<tokio::task::JoinHandle<()>> {
    use tokio::io::AsyncBufReadExt;
    use tokio::net::windows::named_pipe::ServerOptions;
    let name = l911_helper::presentmon_data_pipe(std::process::id());
    let server = ServerOptions::new().first_pipe_instance(true).max_instances(1).create(&name)?;
    Ok(tokio::spawn(async move {
        if server.connect().await.is_err() {
            return;
        }
        let mut rd = tokio::io::BufReader::new(server);
        let mut parser = CsvParser::new(Some(&target));
        let mut line = String::new();
        loop {
            line.clear();
            match rd.read_line(&mut line).await {
                Ok(0) | Err(_) => break,
                Ok(_) => feed_lines(&mut parser, &sink, &line),
            }
        }
        tracing::info!(rows = parser.rows, "PresentMon stream ended");
    }))
}

#[cfg(not(windows))]
pub fn spawn_pipe_reader(_sink: Arc<Mutex<FrameSink>>, _target: String) -> std::io::Result<tokio::task::JoinHandle<()>> {
    Err(std::io::Error::other("Windows only"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sink_feeds_live_and_benchmark() {
        let sink = Mutex::new(FrameSink::default());
        let mut p = CsvParser::new(Some("g.exe"));
        sink.lock().unwrap().bench = Some(Vec::new());
        feed_lines(&mut p, &sink, "Application,SwapChainAddress,TimeInMs,MsBetweenPresents\ng.exe,0x1,1,10\ng.exe,0x1,11,10\nx.exe,0x2,12,5\n");
        let mut s = sink.lock().unwrap();
        assert_eq!(s.bench.as_ref().unwrap().len(), 2);
        let sample = s.tick(5, SensorReading::default(), true);
        assert_eq!(sample.frames, 2);
        assert_eq!(sample.fps, Some(100.0));
        assert_eq!(sample.frametimes, vec![10.0, 10.0]);
        let empty = s.tick(6, SensorReading::default(), true);
        assert_eq!(empty.fps, None);
        assert_eq!(empty.low1, None);
    }

    /// The real pipe: a client writes CSV the way the helper does and frames arrive.
    #[cfg(windows)]
    #[tokio::test(flavor = "multi_thread")]
    async fn pipe_reader_receives_csv() {
        use tokio::io::AsyncWriteExt;
        let sink = Arc::new(Mutex::new(FrameSink::default()));
        let h = spawn_pipe_reader(sink.clone(), "PresentBench.exe".into()).unwrap();
        let name = l911_helper::presentmon_data_pipe(std::process::id());
        let mut c = tokio::net::windows::named_pipe::ClientOptions::new().open(&name).unwrap();
        let csv = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/presentmon-2.6.1-default.csv")).unwrap();
        c.write_all(csv.as_bytes()).await.unwrap();
        drop(c);
        tokio::time::timeout(std::time::Duration::from_secs(5), h).await.unwrap().unwrap();
        assert_eq!(sink.lock().unwrap().total_frames, 258);
    }
}
