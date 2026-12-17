//! Client for the elevated helper `l911-helper.exe` (SYSTEM.md 1.11).
//!
//! The helper is started **on first use** through UAC (`runas`) with a random pipe name and our PID.
//! The client checks that the pipe's server PID is the helper it started; the helper checks that
//! the client PID is ours, and its pipe DACL admits only the current user. Commands are the fixed
//! list in [`l911_helper::Request`]. The helper exits after 10 idle minutes; the next call simply
//! starts it again (one more UAC prompt).
//!
//! `PresentMon` and NVIDIA commands are typed stubs: they return `core.not_implemented` until the
//! perf session implements them in the helper.

use crate::error::{CoreError, Result};
pub use l911_helper::{NvidiaProfileSettings, PriorityLevel};
use l911_helper::{Envelope, ErrorCode, Request, Response, MAX_LINE, PIPE_PREFIX};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// How the helper process is started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelperLaunch {
    /// UAC prompt (`ShellExecuteEx` with `runas`). Production.
    Elevated,
    /// Plain child process (tests and diagnostics; privileged commands will report `denied`).
    Unelevated,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct HelperInfo {
    pub protocol: u32,
    pub elevated: bool,
}

pub struct HelperClient {
    exe: PathBuf,
    launch: HelperLaunch,
    next_id: AtomicU64,
    #[cfg(windows)]
    conn: tokio::sync::Mutex<Option<win::Conn>>,
}

impl HelperClient {
    pub fn new(exe: PathBuf, launch: HelperLaunch) -> Self {
        HelperClient {
            exe,
            launch,
            next_id: AtomicU64::new(1),
            #[cfg(windows)]
            conn: tokio::sync::Mutex::new(None),
        }
    }

    /// `l911-helper.exe` next to the running executable.
    pub fn default_exe() -> PathBuf {
        let name = if cfg!(windows) { "l911-helper.exe" } else { "l911-helper" };
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join(name)))
            .unwrap_or_else(|| PathBuf::from(name))
    }

    pub fn exe(&self) -> &std::path::Path {
        &self.exe
    }

    async fn call(&self, request: Request) -> Result<serde_json::Value> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let env = Envelope { id, request };
        let mut line = serde_json::to_string(&env)?;
        line.push('\n');
        if line.len() > MAX_LINE {
            return Err(CoreError::Helper("request too large".into()));
        }
        let resp = self.round_trip(&line).await?;
        match resp {
            Response::Ok { id: rid, data } if rid == id => Ok(data),
            Response::Error { code, message, .. } => Err(match code {
                ErrorCode::NotImplemented => CoreError::NotImplemented(message),
                ErrorCode::Denied => CoreError::Helper(format!("denied: {message}")),
                ErrorCode::InvalidArgument => CoreError::Helper(format!("invalid argument: {message}")),
                ErrorCode::BadRequest => CoreError::Helper(format!("bad request: {message}")),
                ErrorCode::Failed => CoreError::Helper(message),
            }),
            Response::Ok { .. } => Err(CoreError::Helper("response id mismatch".into())),
        }
    }

    #[cfg(windows)]
    async fn round_trip(&self, line: &str) -> Result<Response> {
        let mut guard = self.conn.lock().await;
        // One retry: the helper may have exited on idle since the last call.
        for attempt in 0..2 {
            if guard.is_none() {
                *guard = Some(win::Conn::start(&self.exe, self.launch).await?);
            }
            let conn = guard.as_mut().expect("connection");
            match conn.exchange(line).await {
                Ok(r) => return Ok(r),
                Err(e) => {
                    *guard = None;
                    if attempt == 1 {
                        return Err(e);
                    }
                    tracing::info!(%e, "helper connection lost, restarting helper");
                }
            }
        }
        unreachable!()
    }

    #[cfg(not(windows))]
    async fn round_trip(&self, _line: &str) -> Result<Response> {
        Err(CoreError::Helper("the elevated helper exists on Windows only".into()))
    }

    pub async fn ping(&self) -> Result<HelperInfo> {
        Ok(serde_json::from_value(self.call(Request::Ping).await?)?)
    }

    /// Activates the power scheme `guid`. Returns the previously active scheme (journal it).
    pub async fn set_power_plan(&self, guid: &str) -> Result<String> {
        let v = self.call(Request::SetPowerPlan { guid: guid.to_string() }).await?;
        v.get("previous")
            .and_then(|p| p.as_str())
            .map(str::to_string)
            .ok_or_else(|| CoreError::Helper("missing previous power plan".into()))
    }

    /// Re-activates `guid`, or the scheme the helper saved at the first `set_power_plan`.
    pub async fn restore_power_plan(&self, guid: Option<&str>) -> Result<()> {
        self.call(Request::RestorePowerPlan { guid: guid.map(str::to_string) }).await.map(|_| ())
    }

    pub async fn purge_standby_list(&self) -> Result<()> {
        self.call(Request::PurgeStandbyList).await.map(|_| ())
    }

    /// Only FiveM/GTA processes are accepted by the helper.
    pub async fn set_process_priority(&self, pid: u32, level: PriorityLevel) -> Result<()> {
        self.call(Request::SetProcessPriority { pid, level }).await.map(|_| ())
    }

    /// Stub until the perf session implements it (returns `core.not_implemented`).
    pub async fn start_presentmon(&self, process_name: &str) -> Result<()> {
        self.call(Request::StartPresentmon { process_name: process_name.to_string() }).await.map(|_| ())
    }

    /// Stub until the perf session implements it.
    pub async fn stop_presentmon(&self) -> Result<()> {
        self.call(Request::StopPresentmon).await.map(|_| ())
    }

    /// Stub until the perf session implements it.
    pub async fn set_nvidia_profile(&self, settings: NvidiaProfileSettings) -> Result<()> {
        self.call(Request::SetNvidiaProfile { settings }).await.map(|_| ())
    }

    /// Stub until the perf session implements it.
    pub async fn restore_nvidia_profile(&self) -> Result<()> {
        self.call(Request::RestoreNvidiaProfile).await.map(|_| ())
    }

    /// Asks a running helper to exit (no-op if none is running).
    pub async fn shutdown(&self) {
        #[cfg(windows)]
        {
            let has = self.conn.lock().await.is_some();
            if has {
                let _ = self.call(Request::Shutdown).await;
                *self.conn.lock().await = None;
            }
        }
    }
}

/// Random, unguessable pipe name.
pub fn new_pipe_name() -> String {
    format!("{PIPE_PREFIX}{}", uuid::Uuid::new_v4().simple())
}

const CONNECT_TIMEOUT: Duration = Duration::from_secs(90);
const REPLY_TIMEOUT: Duration = Duration::from_secs(30);

#[cfg(windows)]
mod win {
    use super::*;
    use std::os::windows::io::AsRawHandle;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, ReadHalf, WriteHalf};
    use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient};
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_CANCELLED, HANDLE, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId;
    use windows_sys::Win32::System::Threading::{GetProcessId, WaitForSingleObject};
    use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

    pub struct Conn {
        reader: BufReader<ReadHalf<NamedPipeClient>>,
        writer: WriteHalf<NamedPipeClient>,
        _process: ProcHandle,
    }

    struct ProcHandle(HANDLE);
    // SAFETY: process handles are thread-agnostic.
    unsafe impl Send for ProcHandle {}
    unsafe impl Sync for ProcHandle {}
    impl ProcHandle {
        fn exited(&self) -> bool {
            // SAFETY: valid handle owned by self.
            !self.0.is_null() && unsafe { WaitForSingleObject(self.0, 0) } == WAIT_OBJECT_0
        }
        fn pid(&self) -> u32 {
            // SAFETY: valid handle owned by self.
            unsafe { GetProcessId(self.0) }
        }
    }
    impl Drop for ProcHandle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: handle owned by self.
                unsafe { CloseHandle(self.0) };
            }
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn spawn(exe: &std::path::Path, args: &str, launch: HelperLaunch) -> Result<ProcHandle> {
        if !exe.is_file() {
            return Err(CoreError::Helper(format!("{} not found", exe.display())));
        }
        match launch {
            HelperLaunch::Unelevated => {
                use std::os::windows::io::IntoRawHandle;
                let child = std::process::Command::new(exe)
                    .args(args.split(' '))
                    .spawn()
                    .map_err(|e| CoreError::Helper(e.to_string()))?;
                Ok(ProcHandle(child.into_raw_handle() as HANDLE))
            }
            HelperLaunch::Elevated => {
                let verb = wide("runas");
                let file = wide(&exe.to_string_lossy());
                let params = wide(args);
                // SAFETY: all strings outlive the call; the struct is zero-initialized then filled.
                unsafe {
                    let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
                    info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
                    info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC;
                    info.lpVerb = verb.as_ptr();
                    info.lpFile = file.as_ptr();
                    info.lpParameters = params.as_ptr();
                    info.nShow = SW_HIDE;
                    if ShellExecuteExW(&mut info) == 0 {
                        return Err(if GetLastError() == ERROR_CANCELLED {
                            CoreError::HelperDenied
                        } else {
                            CoreError::Helper(format!("ShellExecuteEx failed ({})", GetLastError()))
                        });
                    }
                    if info.hProcess.is_null() {
                        return Err(CoreError::Helper("no process handle".into()));
                    }
                    Ok(ProcHandle(info.hProcess))
                }
            }
        }
    }

    impl Conn {
        pub async fn start(exe: &std::path::Path, launch: HelperLaunch) -> Result<Conn> {
            let pipe = new_pipe_name();
            let args = format!("--pipe {pipe} --parent {}", std::process::id());
            let process = spawn(exe, &args, launch)?;
            let helper_pid = process.pid();
            let deadline = tokio::time::Instant::now() + CONNECT_TIMEOUT;
            let client = loop {
                match ClientOptions::new().open(&pipe) {
                    Ok(c) => break c,
                    Err(e) => {
                        if process.exited() {
                            return Err(CoreError::Helper(format!("helper exited before connecting ({e})")));
                        }
                        if tokio::time::Instant::now() >= deadline {
                            return Err(CoreError::Helper("timed out waiting for the helper".into()));
                        }
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                }
            };
            let mut server_pid = 0u32;
            // SAFETY: valid pipe handle, out-pointer to a local.
            let ok = unsafe { GetNamedPipeServerProcessId(client.as_raw_handle() as HANDLE, &mut server_pid) };
            if ok == 0 || server_pid != helper_pid {
                return Err(CoreError::Helper(format!("pipe served by unexpected process {server_pid}")));
            }
            let (r, w) = tokio::io::split(client);
            Ok(Conn { reader: BufReader::new(r), writer: w, _process: process })
        }

        pub async fn exchange(&mut self, line: &str) -> Result<Response> {
            let io = |e: std::io::Error| CoreError::Helper(format!("pipe: {e}"));
            self.writer.write_all(line.as_bytes()).await.map_err(io)?;
            self.writer.flush().await.map_err(io)?;
            let mut buf = String::new();
            let mut limited = (&mut self.reader).take(MAX_LINE as u64 + 1);
            let n = tokio::time::timeout(REPLY_TIMEOUT, limited.read_line(&mut buf))
                .await
                .map_err(|_| CoreError::Helper("helper did not answer".into()))?
                .map_err(io)?;
            if n == 0 {
                return Err(CoreError::Helper("helper closed the pipe".into()));
            }
            serde_json::from_str(buf.trim_end()).map_err(|e| CoreError::Helper(format!("bad response: {e}")))
        }
    }
}
