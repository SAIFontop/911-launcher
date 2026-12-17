//! Supervised background services (SYSTEM.md 1.10): a panicking service is logged and restarted,
//! at most [`MAX_RESTARTS_PER_MINUTE`] times per minute; after that it stays down and a
//! `Notify { level: error }` is published.

use crate::events::{EventBus, NotifyLevel};
use std::collections::VecDeque;
use std::future::Future;
use std::time::{Duration, Instant};

pub const MAX_RESTARTS_PER_MINUTE: usize = 3;

/// Runs `factory()` as a background service on Tauri's async runtime, restarting it after a panic.
/// A service that *returns* is considered finished and is not restarted.
pub fn spawn_supervised<F, Fut>(name: &'static str, bus: EventBus, factory: F) -> tauri::async_runtime::JoinHandle<()>
where
    F: Fn() -> Fut + Send + Sync + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    tauri::async_runtime::spawn(supervise(name, bus, factory))
}

/// The supervision loop itself (usable inside any tokio runtime).
pub async fn supervise<F, Fut>(name: &'static str, bus: EventBus, factory: F)
where
    F: Fn() -> Fut + Send + Sync + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    let mut restarts: VecDeque<Instant> = VecDeque::new();
    loop {
        tracing::info!(service = name, "service starting");
        match tokio::spawn(factory()).await {
            Ok(()) => {
                tracing::info!(service = name, "service finished");
                return;
            }
            Err(e) if e.is_cancelled() => return,
            Err(e) => {
                tracing::error!(service = name, error = %e, "service panicked");
                let now = Instant::now();
                while restarts.front().is_some_and(|t| now.duration_since(*t) > Duration::from_secs(60)) {
                    restarts.pop_front();
                }
                if restarts.len() >= MAX_RESTARTS_PER_MINUTE {
                    tracing::error!(service = name, "service keeps crashing; giving up");
                    bus.notify(NotifyLevel::Error, "service_stopped", name);
                    return;
                }
                restarts.push_back(now);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Arc;

    #[tokio::test]
    async fn restarts_after_panic_then_gives_up() {
        let runs = Arc::new(AtomicU32::new(0));
        let r = runs.clone();
        let bus = EventBus::new();
        let mut rx = bus.subscribe();
        supervise("test", bus, move || {
            let r = r.clone();
            async move {
                r.fetch_add(1, Ordering::SeqCst);
                panic!("boom");
            }
        })
        .await;
        assert_eq!(runs.load(Ordering::SeqCst), 1 + MAX_RESTARTS_PER_MINUTE as u32);
        assert_eq!(rx.try_recv().unwrap().kind(), "Notify");
    }

    #[tokio::test]
    async fn recovers_when_panic_is_transient() {
        let runs = Arc::new(AtomicU32::new(0));
        let r = runs.clone();
        supervise("test", EventBus::new(), move || {
            let r = r.clone();
            async move {
                if r.fetch_add(1, Ordering::SeqCst) == 0 {
                    panic!("first run fails");
                }
            }
        })
        .await;
        assert_eq!(runs.load(Ordering::SeqCst), 2);
    }
}
