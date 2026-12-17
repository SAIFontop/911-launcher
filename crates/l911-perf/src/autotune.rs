//! Guided auto-tune (SYSTEM.md 2.6 "الضبط التلقائي"), as a pure state machine.
//!
//! 1. start from the preset that fits the card's VRAM;
//! 2. measure (a 60 s benchmark the user takes in game);
//! 3. if the 1 % low misses the target, lower **one** setting — the heaviest at its current level
//!    by the cost table below — and measure again;
//! 4. stop when the target is reached or nothing is left to lower;
//! 5. the result is the highest-quality configuration that reached the target (else the fastest one).
//!
//! The service drives it: it writes each configuration to `gta5_settings.xml` while the game is
//! closed and feeds benchmark results back with [`AutoTune::record`].

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use specta::Type;

/// `(key, levels low→high, relative frame cost per level)`. Costs are rough GPU-time shares and only
/// used to order the steps (which setting is "heaviest" right now).
pub const KNOBS: &[(&str, &[f64], &[f64])] = &[
    ("MSAA", &[0.0, 2.0, 4.0, 8.0], &[0.0, 12.0, 22.0, 40.0]),
    ("GrassQuality", &[0.0, 1.0, 2.0, 3.0], &[0.0, 4.0, 8.0, 15.0]),
    ("MaxLodScale", &[0.0, 0.3, 0.6, 1.0], &[0.0, 3.0, 6.0, 10.0]),
    ("ShadowQuality", &[0.0, 1.0, 2.0], &[0.0, 4.0, 8.0]),
    ("ReflectionQuality", &[0.0, 1.0, 2.0, 3.0], &[0.0, 2.0, 4.0, 7.0]),
    ("PostFX", &[0.0, 1.0, 2.0, 3.0], &[0.0, 2.0, 4.0, 7.0]),
    ("Shadow_SoftShadows", &[0.0, 1.0, 2.0, 3.0, 4.0], &[0.0, 1.0, 2.0, 3.0, 6.0]),
    ("SSAO", &[0.0, 1.0, 2.0], &[0.0, 3.0, 5.0]),
    ("ShaderQuality", &[0.0, 1.0, 2.0], &[0.0, 3.0, 6.0]),
    ("LodScale", &[0.5, 0.8, 1.0], &[0.0, 2.0, 4.0]),
    ("ReflectionMSAA", &[0.0, 2.0, 4.0, 8.0], &[0.0, 1.0, 2.0, 4.0]),
    ("ParticleQuality", &[0.0, 1.0, 2.0], &[0.0, 1.0, 3.0]),
    ("WaterQuality", &[0.0, 1.0, 2.0], &[0.0, 1.0, 3.0]),
    ("Tessellation", &[0.0, 1.0, 2.0, 3.0], &[0.0, 1.0, 2.0, 3.0]),
    ("TextureQuality", &[0.0, 1.0, 2.0], &[0.0, 1.0, 2.0]),
];

pub type Config = BTreeMap<String, f64>;

fn level_of(levels: &[f64], v: f64) -> usize {
    // nearest level at or below v
    levels.iter().rposition(|l| *l <= v + 1e-6).unwrap_or(0)
}

/// Sum of the cost of each knob at its level: higher = prettier.
pub fn quality_score(c: &Config) -> f64 {
    KNOBS
        .iter()
        .map(|(k, levels, cost)| c.get(*k).map(|v| cost[level_of(levels, *v)]).unwrap_or(0.0))
        .sum()
}

/// Lowers the heaviest knob one level. `None` when everything is at its lowest level.
pub fn lower_heaviest(c: &Config) -> Option<(Config, String, f64, f64)> {
    let (key, levels, cost, lvl) = KNOBS
        .iter()
        .filter_map(|(k, levels, cost)| {
            let v = *c.get(*k)?;
            let lvl = level_of(levels, v);
            (lvl > 0).then_some((*k, *levels, *cost, lvl))
        })
        // heaviest = the biggest saving from one step down
        .max_by(|a, b| (a.2[a.3] - a.2[a.3 - 1]).total_cmp(&(b.2[b.3] - b.2[b.3 - 1])))?;
    let _ = cost;
    let mut next = c.clone();
    let from = c[key];
    let to = levels[lvl - 1];
    next.insert(key.to_string(), to);
    Some((next, key.to_string(), from, to))
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
pub struct Measurement {
    pub benchmark_id: i64,
    pub avg_fps: f32,
    pub low1: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Step {
    pub config: Config,
    /// Setting changed from the previous step: `(key, from, to)`.
    pub changed: Option<(String, f64, f64)>,
    pub measured: Option<Measurement>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// Waiting for a benchmark of the current step's configuration.
    Measure,
    Done,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct AutoTune {
    pub target_low1: f32,
    pub phase: Phase,
    pub steps: Vec<Step>,
    /// Index into `steps` of the chosen configuration (when done).
    pub best: Option<usize>,
    pub target_reached: bool,
}

impl AutoTune {
    pub fn new(start: Config, target_low1: f32) -> Self {
        AutoTune { target_low1, phase: Phase::Measure, steps: vec![Step { config: start, changed: None, measured: None }], best: None, target_reached: false }
    }

    pub fn current(&self) -> &Step {
        self.steps.last().expect("at least one step")
    }

    /// Records the benchmark of the current configuration and moves on.
    pub fn record(&mut self, m: Measurement) -> Result<(), String> {
        if self.phase != Phase::Measure {
            return Err("auto-tune is not waiting for a measurement".into());
        }
        let last = self.steps.last_mut().expect("step");
        last.measured = Some(m);
        if m.low1 >= self.target_low1 {
            self.finish();
            return Ok(());
        }
        match lower_heaviest(&last.config) {
            Some((next, key, from, to)) => {
                self.steps.push(Step { config: next, changed: Some((key, from, to)), measured: None });
                Ok(())
            }
            None => {
                self.finish();
                Ok(())
            }
        }
    }

    fn finish(&mut self) {
        self.phase = Phase::Done;
        let measured = || self.steps.iter().enumerate().filter_map(|(i, s)| s.measured.map(|m| (i, s, m)));
        let passing = measured().filter(|(_, _, m)| m.low1 >= self.target_low1).max_by(|a, b| quality_score(&a.1.config).total_cmp(&quality_score(&b.1.config)));
        match passing {
            Some((i, _, _)) => {
                self.best = Some(i);
                self.target_reached = true;
            }
            None => {
                self.best = measured().max_by(|a, b| a.2.low1.total_cmp(&b.2.low1)).map(|(i, _, _)| i);
                self.target_reached = false;
            }
        }
        // Nothing measured in the trailing step → drop it.
        if self.steps.last().is_some_and(|s| s.measured.is_none()) {
            self.steps.pop();
        }
    }

    pub fn cancel(&mut self) {
        self.phase = Phase::Cancelled;
    }

    pub fn best_config(&self) -> Option<&Config> {
        self.best.and_then(|i| self.steps.get(i)).map(|s| &s.config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vram::Preset;

    /// Fake game: 1 % low = 140 − cost of the configuration.
    fn fake_low1(c: &Config) -> f32 {
        (140.0 - quality_score(c)) as f32
    }

    fn run(start: Config, target: f32) -> AutoTune {
        let mut t = AutoTune::new(start, target);
        let mut id = 0;
        while t.phase == Phase::Measure {
            id += 1;
            let low1 = fake_low1(&t.current().config);
            t.record(Measurement { benchmark_id: id, avg_fps: low1 * 1.4, low1 }).unwrap();
            assert!(id < 100, "terminates");
        }
        t
    }

    #[test]
    fn stops_at_the_first_config_that_reaches_the_target() {
        let ultra = Preset::Ultra.values();
        let t = run(ultra.clone(), 60.0);
        assert!(t.target_reached);
        let best = t.best_config().unwrap();
        assert!(fake_low1(best) >= 60.0);
        // One step earlier missed the target: the chosen one is the highest quality that reached it.
        let i = t.best.unwrap();
        assert_eq!(i, t.steps.len() - 1);
        assert!(fake_low1(&t.steps[i - 1].config) < 60.0);
        // First step removed MSAA (heaviest single step), one setting per step.
        assert_eq!(t.steps[1].changed.as_ref().unwrap().0, "MSAA");
        for w in t.steps.windows(2) {
            let diff = w[0].config.iter().filter(|(k, v)| w[1].config.get(*k) != Some(v)).count();
            assert_eq!(diff, 1);
        }
    }

    #[test]
    fn already_fast_enough_keeps_the_start() {
        let t = run(Preset::Low.values(), 60.0);
        assert_eq!(t.steps.len(), 1);
        assert_eq!(t.best, Some(0));
        assert!(t.target_reached);
    }

    #[test]
    fn unreachable_target_picks_the_fastest() {
        let t = run(Preset::High.values(), 500.0);
        assert!(!t.target_reached);
        let best = t.best_config().unwrap();
        let max = t.steps.iter().filter_map(|s| s.measured).map(|m| m.low1).fold(f32::MIN, f32::max);
        assert_eq!(fake_low1(best), max);
        assert!(lower_heaviest(best).is_none(), "ended at the lowest settings");
    }

    #[test]
    fn noisy_measurements_choose_highest_passing_quality() {
        // Measurements given by hand: step 0 fails, step 1 passes → done at step 1.
        let mut t = AutoTune::new(Preset::Ultra.values(), 60.0);
        t.record(Measurement { benchmark_id: 1, avg_fps: 70.0, low1: 50.0 }).unwrap();
        t.record(Measurement { benchmark_id: 2, avg_fps: 90.0, low1: 61.0 }).unwrap();
        assert_eq!(t.phase, Phase::Done);
        assert_eq!(t.best, Some(1));
        assert!(t.record(Measurement { benchmark_id: 3, avg_fps: 1.0, low1: 1.0 }).is_err());
    }
}
