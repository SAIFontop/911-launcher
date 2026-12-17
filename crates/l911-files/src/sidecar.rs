//! Client for the `gtaformats` sidecar (protocol: `sidecars/gtaformats/PROTOCOL.md`).
//!
//! - Spawned on demand, `init` sent with the GTA path right after the `hello`.
//! - Requests may be issued concurrently; they are pipelined over one process and matched by id.
//! - The sidecar exits by itself after 60 s idle; the next call respawns it transparently.
//! - Executable lookup: env `L911_GTAFORMATS` → next to the app exe (`gtaformats.exe`, where
//!   the package script installs it) → (debug builds only) the dev build `sidecars/gtaformats/dist/gtaformats.exe`.

use crate::error::{FilesError, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use specta::Type;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::oneshot;

/// Protocol version this client speaks (PROTOCOL.md §2 `hello.protocol`).
pub const PROTOCOL: u32 = 1;
pub const EXE_NAME: &str = "gtaformats.exe";
const HELLO_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Hello {
    pub protocol: u32,
    pub version: String,
    #[serde(default)]
    pub codewalker: Option<String>,
    #[serde(default)]
    pub pid: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct SidecarConfig {
    /// `None` = look it up ([`find_exe`]).
    pub exe: Option<PathBuf>,
    /// Sent with `init` after each spawn (keys + write guard).
    pub gta_path: Option<PathBuf>,
    pub keys_cache: Option<PathBuf>,
    pub idle_secs: u32,
    pub call_timeout: Duration,
}

impl Default for SidecarConfig {
    fn default() -> Self {
        SidecarConfig { exe: None, gta_path: None, keys_cache: None, idle_secs: 60, call_timeout: Duration::from_secs(180) }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct SidecarInfo {
    pub exe: Option<PathBuf>,
    pub running: bool,
    pub hello: Option<Hello>,
    pub keys_loaded: bool,
}

type Pending = Arc<Mutex<HashMap<String, oneshot::Sender<Result<Value>>>>>;

/// One live connection (a process, or any stream pair in tests).
struct Conn {
    writer: Box<dyn AsyncWrite + Send + Unpin>,
    pending: Pending,
    alive: Arc<AtomicBool>,
    hello: Hello,
    child: Option<tokio::process::Child>,
}

impl Conn {
    /// Reads the hello, checks the protocol, then routes every response line to its waiter.
    async fn start<R, W>(reader: R, writer: W) -> Result<Conn>
    where
        R: AsyncRead + Send + Unpin + 'static,
        W: AsyncWrite + Send + Unpin + 'static,
    {
        let mut lines = BufReader::new(reader).lines();
        let first = tokio::time::timeout(HELLO_TIMEOUT, lines.next_line())
            .await
            .map_err(|_| FilesError::SidecarTimeout(HELLO_TIMEOUT.as_secs()))?
            .map_err(|e| FilesError::SidecarExited(e.to_string()))?
            .ok_or_else(|| FilesError::SidecarExited("closed before hello".into()))?;
        let v: Value = serde_json::from_str(&first).map_err(|e| FilesError::SidecarExited(format!("bad hello {first:?}: {e}")))?;
        if v.get("type").and_then(Value::as_str) != Some("hello") {
            return Err(FilesError::SidecarExited(format!("expected hello, got {first}")));
        }
        let hello: Hello = serde_json::from_value(v).map_err(|e| FilesError::SidecarExited(format!("bad hello: {e}")))?;
        if hello.protocol != PROTOCOL {
            return Err(FilesError::SidecarProtocol { got: hello.protocol, expected: PROTOCOL });
        }
        let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
        let alive = Arc::new(AtomicBool::new(true));
        let (p2, a2) = (pending.clone(), alive.clone());
        tokio::spawn(async move {
            while let Ok(Some(line)) = lines.next_line().await {
                route(&p2, &line);
            }
            a2.store(false, Ordering::SeqCst);
            let waiters: Vec<_> = p2.lock().unwrap_or_else(|e| e.into_inner()).drain().collect();
            for (_, tx) in waiters {
                let _ = tx.send(Err(FilesError::SidecarExited("process ended".into())));
            }
        });
        Ok(Conn { writer: Box::new(writer), pending, alive, hello, child: None })
    }
}

fn route(pending: &Pending, line: &str) {
    let Ok(v) = serde_json::from_str::<Value>(line) else {
        tracing::warn!(target: "gtaformats", line, "unparsable line from sidecar");
        return;
    };
    let id = match v.get("id") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => {
            tracing::warn!(target: "gtaformats", line, "sidecar line without id");
            return;
        }
    };
    let Some(tx) = pending.lock().unwrap_or_else(|e| e.into_inner()).remove(&id) else { return };
    let res = if v.get("ok").and_then(Value::as_bool) == Some(true) {
        Ok(v.get("result").cloned().unwrap_or(Value::Null))
    } else {
        let err = v.get("error");
        Err(FilesError::Sidecar {
            code: err.and_then(|e| e.get("code")).and_then(Value::as_str).unwrap_or("internal").to_string(),
            message: err.and_then(|e| e.get("message")).and_then(Value::as_str).unwrap_or_default().to_string(),
        })
    };
    let _ = tx.send(res);
}

struct State {
    conn: Option<Conn>,
    keys_loaded: bool,
}

/// Cheap to clone handle.
#[derive(Clone)]
pub struct Sidecar {
    cfg: Arc<Mutex<SidecarConfig>>,
    state: Arc<tokio::sync::Mutex<State>>,
    next_id: Arc<AtomicU64>,
}

/// Where the executable is, if anywhere.
pub fn find_exe() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("L911_GTAFORMATS").map(PathBuf::from) {
        return p.is_file().then_some(p);
    }
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.to_path_buf())) {
        let p = dir.join(EXE_NAME);
        if p.is_file() {
            return Some(p);
        }
    }
    // Debug builds only: a release build must not pick up the build machine's copy (the distributable
    // build ships without gtaformats and has to report it missing, also on the machine that built it).
    if !cfg!(debug_assertions) {
        return None;
    }
    let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../sidecars/gtaformats/dist").join(EXE_NAME);
    dev.is_file().then_some(dev)
}

impl Sidecar {
    pub fn new(cfg: SidecarConfig) -> Self {
        Sidecar {
            cfg: Arc::new(Mutex::new(cfg)),
            state: Arc::new(tokio::sync::Mutex::new(State { conn: None, keys_loaded: false })),
            next_id: Arc::new(AtomicU64::new(1)),
        }
    }

    fn config(&self) -> SidecarConfig {
        self.cfg.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Changes the GTA path used for `init` (next spawn).
    pub fn set_gta_path(&self, p: Option<PathBuf>) {
        self.cfg.lock().unwrap_or_else(|e| e.into_inner()).gta_path = p;
    }

    pub fn exe(&self) -> Option<PathBuf> {
        match self.config().exe {
            Some(p) => p.is_file().then_some(p),
            None => find_exe(),
        }
    }

    pub async fn info(&self) -> SidecarInfo {
        let st = self.state.lock().await;
        let live = st.conn.as_ref().filter(|c| c.alive.load(Ordering::SeqCst));
        SidecarInfo { exe: self.exe(), running: live.is_some(), hello: live.map(|c| c.hello.clone()), keys_loaded: live.is_some() && st.keys_loaded }
    }

    async fn spawn(&self) -> Result<Conn> {
        let cfg = self.config();
        let exe = self.exe().ok_or_else(|| FilesError::SidecarMissing(EXE_NAME.into()))?;
        let mut cmd = tokio::process::Command::new(&exe);
        cmd.arg("--idle").arg(cfg.idle_secs.to_string());
        if let Some(k) = &cfg.keys_cache {
            cmd.arg("--keys-cache").arg(k);
        }
        cmd.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let mut child = cmd.spawn().map_err(|e| FilesError::SidecarMissing(format!("{}: {e}", exe.display())))?;
        let stdout = child.stdout.take().ok_or_else(|| FilesError::SidecarExited("no stdout".into()))?;
        let stdin = child.stdin.take().ok_or_else(|| FilesError::SidecarExited("no stdin".into()))?;
        if let Some(err) = child.stderr.take() {
            tokio::spawn(async move {
                let mut lines = BufReader::new(err).lines();
                while let Ok(Some(l)) = lines.next_line().await {
                    tracing::debug!(target: "gtaformats", "{l}");
                }
            });
        }
        let mut conn = Conn::start(stdout, stdin).await?;
        conn.child = Some(child);
        tracing::info!(exe = %exe.display(), version = %conn.hello.version, "gtaformats started");
        Ok(conn)
    }

    /// Starts over any stream pair (tests, or a custom transport). Replaces a live connection.
    pub async fn attach<R, W>(&self, reader: R, writer: W) -> Result<Hello>
    where
        R: AsyncRead + Send + Unpin + 'static,
        W: AsyncWrite + Send + Unpin + 'static,
    {
        let conn = Conn::start(reader, writer).await?;
        let hello = conn.hello.clone();
        let mut st = self.state.lock().await;
        st.conn = Some(conn);
        st.keys_loaded = false;
        Ok(hello)
    }

    /// Sends one request on the live connection (spawning it first if needed).
    async fn send(&self, method: &str, params: Value) -> Result<(String, oneshot::Receiver<Result<Value>>)> {
        let mut st = self.state.lock().await;
        let need_spawn = st.conn.as_ref().is_none_or(|c| !c.alive.load(Ordering::SeqCst));
        if need_spawn {
            st.conn = None;
            st.keys_loaded = false;
            let conn = self.spawn().await?;
            st.conn = Some(conn);
            // init with the GTA path (keys + write guard). Failure is logged, not fatal:
            // open archives and loose files work without keys.
            if let Some(gta) = self.config().gta_path {
                let id = self.next_id.fetch_add(1, Ordering::SeqCst).to_string();
                let rx = Self::write_request(st.conn.as_mut().expect("just set"), &id, "init", json!({ "gta_path": gta })).await?;
                match tokio::time::timeout(Duration::from_secs(60), rx).await {
                    Ok(Ok(Ok(_))) => st.keys_loaded = true,
                    Ok(Ok(Err(e))) => tracing::warn!(%e, "gtaformats init failed"),
                    _ => tracing::warn!("gtaformats init did not answer"),
                }
            }
        }
        let id = self.next_id.fetch_add(1, Ordering::SeqCst).to_string();
        let conn = st.conn.as_mut().expect("connection present");
        let rx = Self::write_request(conn, &id, method, params).await?;
        Ok((id, rx))
    }

    async fn write_request(conn: &mut Conn, id: &str, method: &str, params: Value) -> Result<oneshot::Receiver<Result<Value>>> {
        let (tx, rx) = oneshot::channel();
        conn.pending.lock().unwrap_or_else(|e| e.into_inner()).insert(id.to_string(), tx);
        let mut line = serde_json::to_string(&json!({ "id": id, "method": method, "params": params })).expect("json");
        line.push('\n');
        if let Err(e) = async {
            conn.writer.write_all(line.as_bytes()).await?;
            conn.writer.flush().await
        }
        .await
        {
            conn.pending.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
            conn.alive.store(false, Ordering::SeqCst);
            return Err(FilesError::SidecarExited(e.to_string()));
        }
        Ok(rx)
    }

    /// Calls `method` and returns its `result`. Respawns once if the process had just exited.
    pub async fn call(&self, method: &str, params: Value) -> Result<Value> {
        let timeout = self.config().call_timeout;
        for attempt in 0..2 {
            let (_id, rx) = self.send(method, params.clone()).await?;
            match tokio::time::timeout(timeout, rx).await {
                Err(_) => return Err(FilesError::SidecarTimeout(timeout.as_secs())),
                Ok(Err(_)) => return Err(FilesError::SidecarExited("response channel dropped".into())),
                // The process went away between our check and the request (idle exit race): retry once.
                Ok(Ok(Err(FilesError::SidecarExited(m)))) if attempt == 0 => {
                    tracing::debug!(%m, "gtaformats exited during a call; respawning");
                    continue;
                }
                Ok(Ok(r)) => return r,
            }
        }
        Err(FilesError::SidecarExited("respawn failed".into()))
    }

    /// Typed variant of [`Sidecar::call`].
    pub async fn call_as<T: serde::de::DeserializeOwned>(&self, method: &str, params: Value) -> Result<T> {
        let v = self.call(method, params).await?;
        serde_json::from_value(v).map_err(|e| FilesError::Sidecar { code: "protocol.bad_result".into(), message: format!("{method}: {e}") })
    }

    /// Asks the process to exit now.
    pub async fn shutdown(&self) {
        let alive = {
            let st = self.state.lock().await;
            st.conn.as_ref().is_some_and(|c| c.alive.load(Ordering::SeqCst))
        };
        if alive {
            let _ = tokio::time::timeout(Duration::from_secs(3), self.call("shutdown", Value::Null)).await;
        }
        self.state.lock().await.conn = None;
    }
}

// ------------------------------------------------------------------ typed results (PROTOCOL.md §3)

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct RpfEntry {
    pub path: String,
    pub kind: String,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub stored_size: Option<u64>,
    #[serde(default)]
    pub compressed: Option<bool>,
    #[serde(default)]
    pub encrypted: Option<bool>,
    #[serde(default)]
    pub encryption: Option<String>,
    #[serde(default)]
    pub resource_type: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct RpfListing {
    pub path: String,
    pub encryption: String,
    pub entry_count: u32,
    pub entries: Vec<RpfEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct RpfExtracted {
    pub out: String,
    pub size: u64,
    #[serde(default)]
    pub kind: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A minimal in-process server speaking the protocol.
    async fn fake_server(protocol: u32) -> Sidecar {
        let (client_side, server_side) = tokio::io::duplex(64 * 1024);
        let (c_read, c_write) = tokio::io::split(client_side);
        let (s_read, mut s_write) = tokio::io::split(server_side);
        tokio::spawn(async move {
            s_write.write_all(format!("{{\"type\":\"hello\",\"protocol\":{protocol},\"version\":\"test\"}}\n").as_bytes()).await.unwrap();
            let mut lines = BufReader::new(s_read).lines();
            while let Ok(Some(l)) = lines.next_line().await {
                let v: Value = serde_json::from_str(&l).unwrap();
                let id = v["id"].clone();
                let reply = match v["method"].as_str().unwrap() {
                    "ping" => json!({"id": id, "ok": true, "result": {"protocol": 1, "version": "test", "keys_loaded": false}}),
                    "slow" => {
                        tokio::time::sleep(Duration::from_millis(50)).await;
                        json!({"id": id, "ok": true, "result": v["params"]})
                    }
                    "rpf.list" => json!({"id": id, "ok": true, "result": {"path": "x", "encryption": "open", "entry_count": 1,
                        "entries": [{"path": "a/b.dat", "kind": "file", "size": 3, "stored_size": 3, "compressed": false, "encrypted": false}]}}),
                    "shutdown" => {
                        let _ = s_write.write_all(format!("{}\n", json!({"id": id, "ok": true, "result": {"bye": true}})).as_bytes()).await;
                        return;
                    }
                    _ => json!({"id": id, "ok": false, "error": {"code": "protocol.unknown_method", "message": "nope"}}),
                };
                s_write.write_all(format!("{reply}\n").as_bytes()).await.unwrap();
            }
        });
        let sc = Sidecar::new(SidecarConfig { exe: Some(PathBuf::from("Z:\\none.exe")), ..Default::default() });
        if protocol == PROTOCOL {
            sc.attach(c_read, c_write).await.unwrap();
        } else {
            let e = sc.attach(c_read, c_write).await.unwrap_err();
            assert!(matches!(e, FilesError::SidecarProtocol { got: 99, expected: 1 }), "{e:?}");
        }
        sc
    }

    #[tokio::test]
    async fn request_response_and_errors() {
        let sc = fake_server(PROTOCOL).await;
        let v = sc.call("ping", Value::Null).await.unwrap();
        assert_eq!(v["protocol"], 1);
        let e = sc.call("nope", Value::Null).await.unwrap_err();
        let p: l911_core::ErrorPayload = e.into();
        assert_eq!(p.code, "files.sidecar.protocol.unknown_method");
        let l: RpfListing = sc.call_as("rpf.list", json!({"path": "x"})).await.unwrap();
        assert_eq!(l.entries[0].path, "a/b.dat");
    }

    #[tokio::test]
    async fn pipelined_calls_are_matched_by_id() {
        let sc = fake_server(PROTOCOL).await;
        let calls = (0..20).map(|i| {
            let sc = sc.clone();
            async move { sc.call("slow", json!({ "n": i })).await.unwrap()["n"].as_i64().unwrap() }
        });
        let got = futures_join(calls.collect()).await;
        assert_eq!(got, (0..20).collect::<Vec<i64>>());
    }

    async fn futures_join(v: Vec<impl std::future::Future<Output = i64> + Send + 'static>) -> Vec<i64> {
        let handles: Vec<_> = v.into_iter().map(tokio::spawn).collect();
        let mut out = Vec::new();
        for h in handles {
            out.push(h.await.unwrap());
        }
        out
    }

    #[tokio::test]
    async fn protocol_mismatch_refused() {
        fake_server(99).await;
    }

    #[tokio::test]
    async fn exit_fails_pending_and_missing_exe_is_reported() {
        let sc = fake_server(PROTOCOL).await;
        sc.call("shutdown", Value::Null).await.unwrap();
        // The fake server is gone and the configured exe does not exist → respawn fails clearly.
        tokio::time::sleep(Duration::from_millis(50)).await;
        let e = sc.call("ping", Value::Null).await.unwrap_err();
        assert!(matches!(e, FilesError::SidecarMissing(_) | FilesError::SidecarExited(_)), "{e:?}");
    }
}
