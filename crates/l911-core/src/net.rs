//! Latency to the server the game is connected to, shared between sections.
//!
//! The servers section measures it (TCP connect to the connected endpoint, every few seconds while
//! connected) and writes it here; perf reads it when it publishes `PerfSample`, so every sample
//! carries `ping_ms` without a crate dependency between the two sections.

use std::sync::{Arc, Mutex};

/// A reading older than this is not reported (the measuring loop stopped or the server is gone).
pub const PING_MAX_AGE_MS: i64 = 60_000;

/// Cheap to clone; all clones share one value.
#[derive(Clone, Default)]
pub struct LivePing {
    inner: Arc<Mutex<Option<Reading>>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Reading {
    ms: u32,
    at: i64,
}

impl LivePing {
    /// A new measurement (`at` = Unix ms). `None` (no attempt succeeded) keeps the last good value
    /// until it ages out, so one lost probe does not blank the overlay.
    pub fn set(&self, ms: Option<u32>, at: i64) {
        if let Some(ms) = ms {
            *self.inner.lock().expect("live ping") = Some(Reading { ms, at });
        }
    }

    /// Disconnected: forget the value at once.
    pub fn clear(&self) {
        *self.inner.lock().expect("live ping") = None;
    }

    /// The last reading if it is younger than [`PING_MAX_AGE_MS`] at `now`.
    pub fn get(&self, now: i64) -> Option<u32> {
        let r = (*self.inner.lock().expect("live ping"))?;
        (now - r.at <= PING_MAX_AGE_MS).then_some(r.ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_value_is_reported_old_or_cleared_is_not() {
        let p = LivePing::default();
        assert_eq!(p.get(0), None);
        p.set(Some(42), 1_000);
        let clone = p.clone();
        assert_eq!(clone.get(1_000 + PING_MAX_AGE_MS), Some(42));
        assert_eq!(clone.get(1_001 + PING_MAX_AGE_MS), None, "aged out");
        p.set(None, 2_000);
        assert_eq!(p.get(2_000), Some(42), "a failed probe keeps the last value");
        p.set(Some(50), 3_000);
        assert_eq!(p.get(3_000), Some(50));
        p.clear();
        assert_eq!(clone.get(3_000), None);
    }
}
