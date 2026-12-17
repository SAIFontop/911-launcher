//! Peak hours (SYSTEM.md 2.1 "التاريخ"): average players per hour of the week (7 × 24).

use crate::model::Sample;
use chrono::{Datelike, Local, TimeZone, Timelike};

pub const SLOTS: usize = 7 * 24;

/// Slot of a timestamp in the user's local time: `weekday (0 = Monday) * 24 + hour`.
pub fn local_slot(at_ms: i64) -> usize {
    match Local.timestamp_millis_opt(at_ms).single() {
        Some(t) => t.weekday().num_days_from_monday() as usize * 24 + t.hour() as usize,
        None => 0,
    }
}

/// 168 averages (`None` = no sample in that slot) and the busiest slot.
pub fn peak_grid(samples: &[Sample], slot_of: impl Fn(i64) -> usize) -> (Vec<Option<f32>>, Option<u32>) {
    let mut sum = [0f64; SLOTS];
    let mut n = [0u32; SLOTS];
    for s in samples {
        let i = slot_of(s.at).min(SLOTS - 1);
        sum[i] += s.clients as f64;
        n[i] += 1;
    }
    let grid: Vec<Option<f32>> = (0..SLOTS).map(|i| (n[i] > 0).then(|| (sum[i] / n[i] as f64) as f32)).collect();
    let peak = grid
        .iter()
        .enumerate()
        .filter_map(|(i, v)| v.map(|v| (i, v)))
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i as u32);
    (grid, peak)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn averages_per_weekday_hour() {
        const H: i64 = 3_600_000;
        // UTC slot function so the test does not depend on the machine's time zone.
        // 1970-01-05 was a Monday.
        let monday = 4 * 24 * H;
        let utc = |at: i64| (((at - monday) / H).rem_euclid(SLOTS as i64)) as usize;
        let samples = vec![
            Sample { at: monday + 20 * H, clients: 100, ping_ms: None },
            Sample { at: monday + 20 * H + 300_000, clients: 200, ping_ms: None },
            Sample { at: monday + 7 * 24 * H + 20 * H, clients: 300, ping_ms: None }, // next Monday 20:00
            Sample { at: monday + 24 * H + 3 * H, clients: 10, ping_ms: None },        // Tuesday 03:00
        ];
        let (grid, peak) = peak_grid(&samples, utc);
        assert_eq!(grid.len(), 168);
        assert_eq!(grid[20], Some(200.0));
        assert_eq!(grid[24 + 3], Some(10.0));
        assert_eq!(grid[0], None);
        assert_eq!(peak, Some(20));
        assert_eq!(peak_grid(&[], utc), (vec![None; 168], None));
        assert!(local_slot(0) < SLOTS);
    }
}
