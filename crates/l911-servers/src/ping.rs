//! TCP-connect ping (SYSTEM.md 2.1 "الـ ping"): 3 attempts on the server's port, average of the
//! successful ones. ICMP is usually blocked, and TCP is what the client uses anyway.

use std::time::{Duration, Instant};
use tokio::net::TcpStream;

pub const ATTEMPTS: u32 = 3;
pub const TIMEOUT: Duration = Duration::from_millis(1500);

/// Average connect time in ms, or `None` when no attempt succeeded.
pub async fn tcp_ping(host: &str, port: u16) -> Option<u32> {
    tcp_ping_n(host, port, ATTEMPTS).await
}

/// [`tcp_ping`] with a chosen number of attempts (the live loop uses fewer, more often).
pub async fn tcp_ping_n(host: &str, port: u16, attempts: u32) -> Option<u32> {
    // Resolve once, so DNS time is not counted as latency.
    let addr = tokio::time::timeout(TIMEOUT, tokio::net::lookup_host((host, port))).await.ok()?.ok()?.next()?;
    let mut total = Duration::ZERO;
    let mut ok = 0u32;
    for i in 0..attempts.max(1) {
        if i > 0 {
            tokio::time::sleep(Duration::from_millis(60)).await;
        }
        let start = Instant::now();
        if let Ok(Ok(stream)) = tokio::time::timeout(TIMEOUT, TcpStream::connect(addr)).await {
            total += start.elapsed();
            ok += 1;
            drop(stream);
        }
    }
    (ok > 0).then(|| ((total.as_secs_f64() * 1000.0) / ok as f64).round().max(1.0) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn pings_a_local_listener_and_fails_on_a_closed_port() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let accept = tokio::spawn(async move {
            for _ in 0..ATTEMPTS {
                let _ = listener.accept().await;
            }
        });
        let ms = tcp_ping("127.0.0.1", port).await;
        assert!(ms.is_some_and(|m| m < 1000));
        accept.await.unwrap();
        // Port 9 (discard) is closed on a normal machine → refused quickly.
        let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = closed.local_addr().unwrap().port();
        drop(closed);
        assert_eq!(tcp_ping("127.0.0.1", port).await, None);
    }
}
