//! HTTP access, gentle with the public API (SYSTEM.md 2.1 "حدود الطلبات"):
//! at most 4 parallel API requests, pause with exponential backoff on 429, 60 s response cache.

use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;

/// Verified base (findings §1): the old `servers-frontend.fivem.net` host answers 404.
pub const API_BASE: &str = "https://frontend.cfx-services.net/api/servers/";
pub const MAX_PARALLEL_API: usize = 4;
/// `single/` is served with `Cache-Control: max-age=60`.
pub const SINGLE_TTL: Duration = Duration::from_secs(60);
const MAX_BACKOFF: Duration = Duration::from_secs(600);

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ApiError {
    #[error("network: {0}")]
    Network(String),
    #[error("timed out")]
    Timeout,
    #[error("http {0}")]
    Status(u16),
    #[error("not found")]
    NotFound,
    #[error("API paused after HTTP 429 until {0}")]
    Paused(i64),
    #[error("invalid response: {0}")]
    Invalid(String),
}

impl ApiError {
    pub fn code(&self) -> &'static str {
        match self {
            ApiError::Network(_) => "servers.network",
            ApiError::Timeout => "servers.timeout",
            ApiError::Status(_) => "servers.http",
            ApiError::NotFound => "servers.not_found",
            ApiError::Paused(_) => "servers.api_paused",
            ApiError::Invalid(_) => "servers.invalid_response",
        }
    }
}

impl From<ApiError> for l911_core::ErrorPayload {
    fn from(e: ApiError) -> Self {
        l911_core::ErrorPayload::new(e.code(), Some(e.to_string()))
    }
}

fn map_reqwest(e: reqwest::Error) -> ApiError {
    if e.is_timeout() {
        ApiError::Timeout
    } else {
        ApiError::Network(e.without_url().to_string())
    }
}

/// Exponential pause after HTTP 429 (or the server's `Retry-After`).
#[derive(Debug, Default)]
pub struct Backoff {
    until: Option<Instant>,
    until_ms: Option<i64>,
    strikes: u32,
}

impl Backoff {
    pub fn on_429(&mut self, retry_after: Option<Duration>, now: Instant, now_ms: i64) -> Duration {
        self.strikes = (self.strikes + 1).min(16);
        let exp = Duration::from_secs(1u64 << (self.strikes.min(10) - 1)).max(Duration::from_secs(2));
        let delay = retry_after.unwrap_or(exp).min(MAX_BACKOFF);
        self.until = Some(now + delay);
        self.until_ms = Some(now_ms + delay.as_millis() as i64);
        delay
    }
    pub fn on_success(&mut self) {
        self.strikes = 0;
        self.until = None;
        self.until_ms = None;
    }
    /// Remaining pause, if any.
    pub fn remaining(&self, now: Instant) -> Option<Duration> {
        self.until.and_then(|u| u.checked_duration_since(now)).filter(|d| !d.is_zero())
    }
    pub fn until_ms(&self, now: Instant) -> Option<i64> {
        self.remaining(now).and(self.until_ms)
    }
}

fn retry_after(resp: &reqwest::Response) -> Option<Duration> {
    resp.headers().get(reqwest::header::RETRY_AFTER)?.to_str().ok()?.trim().parse::<u64>().ok().map(Duration::from_secs)
}

pub struct Api {
    client: reqwest::Client,
    base: String,
    sem: Arc<Semaphore>,
    backoff: Mutex<Backoff>,
    cache: Mutex<HashMap<String, (Instant, Value)>>,
}

impl Api {
    pub fn new(base: &str) -> Result<Api, ApiError> {
        let client = reqwest::Client::builder()
            .user_agent(concat!("911Launcher/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::limited(3))
            .build()
            .map_err(map_reqwest)?;
        Ok(Api {
            client,
            base: base.trim_end_matches('/').to_string() + "/",
            sem: Arc::new(Semaphore::new(MAX_PARALLEL_API)),
            backoff: Mutex::new(Backoff::default()),
            cache: Mutex::new(HashMap::new()),
        })
    }

    pub fn paused_until(&self) -> Option<i64> {
        self.backoff.lock().unwrap().until_ms(Instant::now())
    }

    /// One API request under the limiter and the 429 pause.
    async fn api_get(&self, path: &str, timeout: Duration) -> Result<reqwest::Response, ApiError> {
        if let Some(until) = self.paused_until() {
            return Err(ApiError::Paused(until));
        }
        let _permit = self.sem.acquire().await.map_err(|_| ApiError::Network("limiter closed".into()))?;
        let resp = self.client.get(format!("{}{}", self.base, path)).timeout(timeout).send().await.map_err(map_reqwest)?;
        let status = resp.status().as_u16();
        if status == 429 {
            let ra = retry_after(&resp);
            let mut b = self.backoff.lock().unwrap();
            let delay = b.on_429(ra, Instant::now(), l911_core::now_ms());
            tracing::warn!(?delay, "server list API answered 429; pausing");
            return Err(ApiError::Paused(b.until_ms(Instant::now()).unwrap_or_default()));
        }
        if status == 404 {
            return Err(ApiError::NotFound);
        }
        if !(200..300).contains(&status) {
            return Err(ApiError::Status(status));
        }
        self.backoff.lock().unwrap().on_success();
        Ok(resp)
    }

    /// Full master list (`streamRedir/` → `stream/<ts>/`), decompressed.
    pub async fn stream(&self) -> Result<Vec<u8>, ApiError> {
        let resp = self.api_get("streamRedir/", Duration::from_secs(90)).await?;
        let bytes = resp.bytes().await.map_err(map_reqwest)?;
        Ok(bytes.to_vec())
    }

    /// `single/<key>`, cached for `max_age` (≤ 60 s is what the API itself allows).
    pub async fn single(&self, key: &str, max_age: Duration) -> Result<Value, ApiError> {
        if !key.bytes().all(|b| b.is_ascii_alphanumeric()) || key.is_empty() || key.len() > 16 {
            return Err(ApiError::Invalid("bad server key".into()));
        }
        if let Some((at, v)) = self.cache.lock().unwrap().get(key) {
            if at.elapsed() < max_age {
                return Ok(v.clone());
            }
        }
        let resp = self.api_get(&format!("single/{key}"), Duration::from_secs(8)).await?;
        let v: Value = resp.json().await.map_err(|e| ApiError::Invalid(e.to_string()))?;
        if v.get("Data").is_none() {
            return Err(ApiError::NotFound);
        }
        let mut cache = self.cache.lock().unwrap();
        if cache.len() > 512 {
            cache.retain(|_, (at, _)| at.elapsed() < SINGLE_TTL);
        }
        cache.insert(key.to_string(), (Instant::now(), v.clone()));
        Ok(v)
    }

    /// A server's own `info.json` / `dynamic.json` / `players.json` (not the public API).
    /// One retry: some servers reset the first connection (findings §3).
    pub async fn server_json(&self, base_url: &str, file: &str, timeout: Duration) -> Result<Value, ApiError> {
        let url = format!("{base_url}{file}");
        let mut last = ApiError::Timeout;
        for attempt in 0..2 {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
            match self.client.get(&url).timeout(timeout).send().await {
                Ok(resp) => {
                    let status = resp.status().as_u16();
                    if status == 404 || status == 403 {
                        return Err(ApiError::NotFound);
                    }
                    if !(200..300).contains(&status) {
                        return Err(ApiError::Status(status));
                    }
                    return resp.json().await.map_err(|e| ApiError::Invalid(e.to_string()));
                }
                Err(e) => last = map_reqwest(e),
            }
        }
        Err(last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_grows_and_resets() {
        let mut b = Backoff::default();
        let t0 = Instant::now();
        assert_eq!(b.remaining(t0), None);
        assert_eq!(b.on_429(None, t0, 0), Duration::from_secs(2));
        assert_eq!(b.on_429(None, t0, 0), Duration::from_secs(2));
        assert_eq!(b.on_429(None, t0, 0), Duration::from_secs(4));
        assert_eq!(b.on_429(None, t0, 0), Duration::from_secs(8));
        assert!(b.remaining(t0).is_some());
        assert_eq!(b.until_ms(t0), Some(8_000));
        // Retry-After wins, capped at 10 minutes
        assert_eq!(b.on_429(Some(Duration::from_secs(30)), t0, 0), Duration::from_secs(30));
        assert_eq!(b.on_429(Some(Duration::from_secs(99_999)), t0, 0), Duration::from_secs(600));
        for _ in 0..30 {
            assert!(b.on_429(None, t0, 0) <= Duration::from_secs(600));
        }
        b.on_success();
        assert_eq!(b.remaining(t0), None);
        assert_eq!(b.on_429(None, t0, 0), Duration::from_secs(2));
        // the pause ends by itself
        assert_eq!(b.remaining(t0 + Duration::from_secs(3)), None);
    }

    #[tokio::test]
    async fn rejects_bad_keys_without_a_request() {
        let api = Api::new("http://127.0.0.1:9/").unwrap();
        assert_eq!(api.single("../x", SINGLE_TTL).await, Err(ApiError::Invalid("bad server key".into())));
        assert_eq!(api.single("", SINGLE_TTL).await, Err(ApiError::Invalid("bad server key".into())));
    }

    #[tokio::test]
    async fn limiter_allows_four_in_flight() {
        let api = Api::new(API_BASE).unwrap();
        let p: Vec<_> = (0..MAX_PARALLEL_API).map(|_| api.sem.clone().try_acquire_owned().unwrap()).collect();
        assert!(api.sem.clone().try_acquire_owned().is_err(), "a fifth request waits");
        drop(p);
        assert_eq!(api.sem.available_permits(), MAX_PARALLEL_API);
    }
}
