//! `StartPresentmon` / `StopPresentmon` (SYSTEM.md 1.11, 2.6).
//!
//! PresentMon needs ETW (admin), so the elevated helper runs it. Safety rules:
//! - only the pinned binary runs: it is opened **without write/delete sharing**, its SHA-256 is
//!   checked against [`l911_helper::PRESENTMON_SHA256`] through that handle, and the handle is kept
//!   open until the process has started, so the file cannot be swapped in between;
//! - the target must be a FiveM/GTA game process name ([`l911_helper::presentmon_target_allowed`]);
//!   arguments are passed as separate argv entries, never through a shell;
//! - CSV goes only to the launcher that started the helper: the helper connects to
//!   [`l911_helper::presentmon_data_pipe`]`(parent)` and checks that the pipe's server PID is that parent;
//! - PresentMon runs in a kill-on-close job object, so it dies with the helper, and its ETW session is
//!   stopped explicitly on stop/exit (an ETW session outlives a killed process).

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use l911_helper::{
    presentmon_data_pipe, presentmon_target_allowed, ErrorCode, PRESENTMON_EXE, PRESENTMON_SESSION, PRESENTMON_SHA256,
    PRESENTMON_VERSION,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
    TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId;
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

pub type CmdError = (ErrorCode, String);
const FILE_SHARE_READ: u32 = 0x1;

/// A running PresentMon. Dropping it stops PresentMon and its ETW session.
pub struct Run {
    exe: PathBuf,
    child: Child,
    job: Job,
    forward: Option<JoinHandle<()>>,
    pub process_name: String,
}

impl Run {
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// Terminates PresentMon, stops the ETW session and waits for the forwarder to finish.
    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        self.job.terminate();
        let _ = self.child.wait();
        stop_session(&self.exe);
        if let Some(h) = self.forward.take() {
            let _ = h.join();
        }
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        if self.forward.is_some() {
            self.shutdown();
        }
    }
}

/// Where the pinned binary is looked up: `presentmon\` beside the helper (packaged layout), then the
/// same folder itself; debug builds also use the repo's `sidecars/presentmon/bin` (fetched by `fetch.ps1`).
pub fn locate_exe() -> Option<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)) {
        dirs.push(dir.join("presentmon"));
        dirs.push(dir);
    }
    if cfg!(debug_assertions) {
        dirs.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../sidecars/presentmon/bin"));
    }
    dirs.into_iter().map(|d| d.join(PRESENTMON_EXE)).find(|p| p.is_file())
}

/// Opens `path` denying writers and deleters, and checks its SHA-256. The returned handle must stay
/// open until the process has been created.
pub fn open_verified(path: &Path, expected_sha256: &str) -> Result<File, CmdError> {
    let mut f = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)
        .map_err(|e| (ErrorCode::Failed, format!("open {}: {e}", path.display())))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).map_err(|e| (ErrorCode::Failed, format!("read PresentMon: {e}")))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    let got = hex(&h.finalize());
    if !got.eq_ignore_ascii_case(expected_sha256) {
        return Err((ErrorCode::Denied, format!("PresentMon checksum mismatch ({got})")));
    }
    Ok(f)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Connects to the launcher's data pipe and checks the server is `parent`.
pub fn connect_data_pipe(parent: u32, timeout: Duration) -> Result<File, CmdError> {
    let name = presentmon_data_pipe(parent);
    let start = Instant::now();
    let pipe = loop {
        match std::fs::OpenOptions::new().write(true).open(&name) {
            Ok(f) => break f,
            Err(e) if start.elapsed() < timeout => {
                let _ = e;
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => {
                return Err((ErrorCode::InvalidArgument, format!("launcher is not listening on {name}: {e}")));
            }
        }
    };
    let mut server = 0u32;
    // SAFETY: valid pipe handle, out-pointer to a local.
    let ok = unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle() as HANDLE, &mut server) };
    if ok == 0 || server != parent {
        return Err((ErrorCode::Denied, format!("data pipe served by pid {server}, not the launcher")));
    }
    Ok(pipe)
}

/// `StartPresentmon`: validates, verifies, connects, spawns and forwards stdout.
pub fn start(process_name: &str, parent: u32) -> Result<Run, CmdError> {
    if !presentmon_target_allowed(process_name) {
        return Err((ErrorCode::Denied, format!("{process_name} is not a FiveM/GTA game process")));
    }
    let exe = locate_exe().ok_or((ErrorCode::Failed, format!("{PRESENTMON_EXE} not found beside the helper")))?;
    let pipe = connect_data_pipe(parent, Duration::from_secs(3))?;
    let args: Vec<String> = vec![
        "--process_name".into(),
        process_name.into(),
        "--output_stdout".into(),
        "--no_console_stats".into(),
        "--session_name".into(),
        PRESENTMON_SESSION.into(),
        "--stop_existing_session".into(),
    ];
    spawn(&exe, PRESENTMON_SHA256, &args, pipe, process_name)
}

/// Spawns the verified binary with `args` and forwards its stdout lines to `sink`.
/// Fails if PresentMon exits within the first second (e.g. not elevated), with its own message.
pub fn spawn(exe: &Path, sha256: &str, args: &[String], sink: File, label: &str) -> Result<Run, CmdError> {
    let guard = open_verified(exe, sha256)?;
    let job = Job::new()?;
    let mut child = Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| (ErrorCode::Failed, format!("start PresentMon: {e}")))?;
    drop(guard);
    job.assign(&child)?;

    let stdout = child.stdout.take().expect("piped stdout");
    let mut stderr = child.stderr.take().expect("piped stderr");
    let err_text = Arc::new(Mutex::new(String::new()));
    let err_sink = err_text.clone();
    std::thread::spawn(move || {
        let mut raw = Vec::new();
        let _ = stderr.read_to_end(&mut raw);
        if let Ok(mut e) = err_sink.lock() {
            *e = decode_console(&raw);
        }
    });
    let forward = std::thread::spawn(move || forward_lines(stdout, sink));

    let mut run = Run { exe: exe.to_path_buf(), child, job, forward: Some(forward), process_name: label.to_string() };
    let deadline = Instant::now() + Duration::from_millis(1200);
    while Instant::now() < deadline {
        if let Ok(Some(status)) = run.child.try_wait() {
            std::thread::sleep(Duration::from_millis(100));
            let msg = err_text.lock().map(|s| s.trim().to_string()).unwrap_or_default();
            // A finished replay (--etl_file) is not an error; a live capture that ends at once is.
            if status.success() && !args.iter().any(|a| a == "--process_name") {
                return Ok(run);
            }
            run.forward.take().map(|h| h.join());
            stop_session(exe);
            return Err((ErrorCode::Failed, format!("PresentMon exited ({status}): {}", first_line(&msg))));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(run)
}

/// The `error:` line (plus its continuation lines) of PresentMon's console output, else the first line.
fn first_line(s: &str) -> String {
    let lines: Vec<&str> = s.lines().map(str::trim).collect();
    if let Some(i) = lines.iter().position(|l| l.starts_with("error:")) {
        let mut out = lines[i].to_string();
        for l in &lines[i + 1..] {
            if l.is_empty() || l.starts_with("warning:") {
                break;
            }
            out.push(' ');
            out.push_str(l);
        }
        return out;
    }
    lines.into_iter().find(|l| !l.is_empty()).unwrap_or("no output").to_string()
}

/// PresentMon writes its console messages as UTF-16LE (with BOM) when redirected.
fn decode_console(raw: &[u8]) -> String {
    let utf16 = raw.starts_with(&[0xFF, 0xFE]) || (raw.len() > 3 && raw[1] == 0 && raw[3] == 0);
    if utf16 {
        let body = raw.strip_prefix(&[0xFF, 0xFE][..]).unwrap_or(raw);
        let units: Vec<u16> = body.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(raw).into_owned()
    }
}

fn forward_lines(stdout: impl Read, mut sink: File) {
    let mut rd = BufReader::new(stdout);
    let mut line = String::new();
    loop {
        line.clear();
        match rd.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                if !line.ends_with('\n') {
                    line.push('\n');
                }
                if sink.write_all(line.as_bytes()).is_err() {
                    break;
                }
            }
        }
    }
    let _ = sink.flush();
}

/// Stops our named ETW session (PresentMon `--terminate_existing_session`); quiet and bounded.
fn stop_session(exe: &Path) {
    let Ok(_guard) = open_verified(exe, PRESENTMON_SHA256) else { return };
    let child = Command::new(exe)
        .args(["--session_name", PRESENTMON_SESSION, "--terminate_existing_session"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
    if let Ok(mut c) = child {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            if let Ok(Some(_)) = c.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = c.kill();
        let _ = c.wait();
    }
}

pub fn status_json(run: &mut Option<Run>) -> serde_json::Value {
    if let Some(r) = run.as_mut() {
        if r.is_alive() {
            return json!({ "running": true, "pid": r.pid(), "process_name": r.process_name, "version": PRESENTMON_VERSION });
        }
    }
    json!({ "running": false, "version": PRESENTMON_VERSION })
}

/// Kill-on-close job object.
struct Job(HANDLE);

// SAFETY: a job handle can be used from any thread.
unsafe impl Send for Job {}

impl Job {
    fn new() -> Result<Job, CmdError> {
        // SAFETY: anonymous job; limits struct is zero-initialised then filled.
        unsafe {
            let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if h.is_null() {
                return Err((ErrorCode::Failed, "CreateJobObject failed".into()));
            }
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = SetInformationJobObject(
                h,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const std::ffi::c_void,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            if ok == 0 {
                CloseHandle(h);
                return Err((ErrorCode::Failed, "SetInformationJobObject failed".into()));
            }
            Ok(Job(h))
        }
    }

    fn assign(&self, child: &Child) -> Result<(), CmdError> {
        // SAFETY: both handles are valid for the duration of the call.
        let ok = unsafe { AssignProcessToJobObject(self.0, child.as_raw_handle() as HANDLE) };
        if ok == 0 {
            return Err((ErrorCode::Failed, "AssignProcessToJobObject failed".into()));
        }
        Ok(())
    }

    fn terminate(&self) {
        // SAFETY: valid job handle.
        unsafe { TerminateJobObject(self.0, 1) };
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: handle owned by self; closing it kills remaining processes (KILL_ON_JOB_CLOSE).
        unsafe { CloseHandle(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::windows::named_pipe::ServerOptions;

    fn pinned() -> Option<PathBuf> {
        let p = locate_exe();
        if p.is_none() {
            eprintln!("skipped: run sidecars/presentmon/fetch.ps1 first");
        }
        p
    }

    #[test]
    fn console_messages_are_decoded() {
        let text = "warning: needs admin\r\n  to query\r\nerror: failed to start trace session: access denied.\r\n   PresentMon requires either administrative privileges\r\n";
        let mut raw = vec![0xFF, 0xFE];
        raw.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        let decoded = decode_console(&raw);
        assert_eq!(
            first_line(&decoded),
            "error: failed to start trace session: access denied. PresentMon requires either administrative privileges"
        );
        assert_eq!(first_line(&decode_console(b"plain\n")), "plain");
    }

    #[test]
    fn checksum_is_enforced() {
        let dir = tempfile::tempdir().unwrap();
        let fake = dir.path().join(PRESENTMON_EXE);
        std::fs::write(&fake, b"not presentmon").unwrap();
        let e = open_verified(&fake, PRESENTMON_SHA256).unwrap_err();
        assert_eq!(e.0, ErrorCode::Denied, "{e:?}");
        // While verified, the file cannot be replaced.
        let good = Sha256::digest(b"not presentmon");
        let held = open_verified(&fake, &hex(&good)).unwrap();
        assert!(std::fs::write(&fake, b"swapped").is_err(), "write must be denied while held");
        assert!(std::fs::remove_file(&fake).is_err(), "delete must be denied while held");
        drop(held);
        if let Some(real) = pinned() {
            open_verified(&real, PRESENTMON_SHA256).unwrap();
        }
    }

    #[test]
    fn rejects_non_game_targets_before_anything_runs() {
        for bad in ["explorer.exe", "FiveM.exe", "x --etl_file c:\\a.etl"] {
            let e = start(bad, std::process::id()).err().unwrap();
            assert_eq!(e.0, ErrorCode::Denied, "{bad}");
        }
    }

    #[test]
    fn data_pipe_must_be_served_by_the_parent() {
        // Nobody listening → clear error.
        let e = connect_data_pipe(u32::MAX - 7, Duration::from_millis(200)).unwrap_err();
        assert_eq!(e.0, ErrorCode::InvalidArgument);
        // A pipe squatted by another process (here: us, pretending to be the launcher of pid 4) → denied.
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _guard = rt.enter();
        let _server = ServerOptions::new().first_pipe_instance(true).create(presentmon_data_pipe(4)).unwrap();
        let e = connect_data_pipe(4, Duration::from_secs(1)).unwrap_err();
        assert_eq!(e.0, ErrorCode::Denied, "{e:?}");
        // The real parent's pipe is accepted.
        let _own = ServerOptions::new().first_pipe_instance(true).create(presentmon_data_pipe(std::process::id())).unwrap();
        connect_data_pipe(std::process::id(), Duration::from_secs(1)).unwrap();
    }

    /// Real binary, real (recorded) ETW data: PresentMon replays Intel's test trace without elevation,
    /// and every CSV line reaches the pipe in order.
    #[test]
    fn forwards_presentmon_csv_to_the_pipe() {
        let Some(exe) = pinned() else { return };
        let etl = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../sidecars/presentmon/bin/test_case_5.etl");
        if !etl.is_file() {
            eprintln!("skipped: {} missing (fetch.ps1 -WithTestTrace)", etl.display());
            return;
        }
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        let name = format!(r"\\.\pipe\l911-presentmon-test-{}", std::process::id());
        let server = rt.block_on(async { ServerOptions::new().first_pipe_instance(true).create(&name).unwrap() });
        let reader = rt.spawn(async move {
            use tokio::io::AsyncReadExt;
            let mut server = server;
            server.connect().await.unwrap();
            let mut out = String::new();
            server.read_to_string(&mut out).await.unwrap();
            out
        });
        let sink = loop {
            if let Ok(f) = std::fs::OpenOptions::new().write(true).open(&name) {
                break f;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let args: Vec<String> = vec![
            "--etl_file".into(),
            etl.to_string_lossy().into(),
            "--output_stdout".into(),
            "--no_console_stats".into(),
            "--session_name".into(),
            format!("{PRESENTMON_SESSION}Test"),
        ];
        let run = spawn(&exe, PRESENTMON_SHA256, &args, sink, "etl").unwrap();
        let mut run = run;
        let _ = run.child.wait();
        run.forward.take().unwrap().join().unwrap();
        let csv = rt.block_on(reader).unwrap();
        let mut expected = String::new();
        File::open(Path::new(env!("CARGO_MANIFEST_DIR")).join("../l911-perf/tests/data/presentmon-2.6.1-default.csv"))
            .unwrap()
            .read_to_string(&mut expected)
            .unwrap();
        let norm = |s: &str| s.replace("\r\n", "\n").trim_start_matches('\u{feff}').trim_end().to_string();
        assert_eq!(norm(&csv), norm(&expected));
        drop(run);
    }
}
