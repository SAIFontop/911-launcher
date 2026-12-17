//! Windows implementation of the helper server and its commands.

use std::ffi::c_void;
use std::os::windows::io::AsRawHandle;
use std::ptr::null_mut;
use std::time::Duration;

use l911_helper::{normalize_guid, priority_target_allowed, Envelope, ErrorCode, PriorityLevel, Request, Response, MAX_LINE};
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use tokio::time::Instant;
use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, LocalFree, ERROR_NOT_ALL_ASSIGNED, HANDLE, WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    AdjustTokenPrivileges, GetTokenInformation, LookupPrivilegeValueW, TokenUser, LUID_AND_ATTRIBUTES,
    PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, SE_PRIVILEGE_ENABLED, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES,
    TOKEN_QUERY, TOKEN_USER,
};
use windows_sys::Win32::System::Pipes::GetNamedPipeClientProcessId;
use windows_sys::Win32::System::Power::{PowerGetActiveScheme, PowerSetActiveScheme};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW, SetPriorityClass,
    WaitForSingleObject, ABOVE_NORMAL_PRIORITY_CLASS, HIGH_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION, PROCESS_SYNCHRONIZE,
};

use crate::Args;

type CmdResult = Result<serde_json::Value, (ErrorCode, String)>;

#[derive(Default)]
struct State {
    /// Scheme that was active before the first `SetPowerPlan` of this helper's lifetime.
    saved_power_plan: Option<String>,
    /// Launcher PID (`--parent`): the only process PresentMon data is sent to.
    parent: u32,
    /// Running PresentMon (dropped = stopped, also when the helper exits).
    presentmon: Option<crate::presentmon::Run>,
}

enum ConnEnd {
    Disconnected,
    Shutdown,
}

pub async fn serve(args: Args) -> i32 {
    let sd = match SecurityDescriptor::current_user_only() {
        Ok(sd) => sd,
        Err(e) => {
            eprintln!("l911-helper: security descriptor: {e}");
            return 3;
        }
    };
    let parent = ParentWatch::open(args.parent);
    let idle = Duration::from_secs(args.idle_secs);
    let mut deadline = Instant::now() + idle;
    let mut state = State { parent: args.parent, ..Default::default() };
    let mut first = true;
    // A rejected or aborted connection is disconnected and its pipe instance reused: with
    // `max_instances(1)` a new instance cannot be created while that client still holds a handle.
    let mut reuse: Option<NamedPipeServer> = None;

    loop {
        let server = if let Some(s) = reuse.take() {
            s
        } else {
            let mut sa = SECURITY_ATTRIBUTES {
                nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: sd.0,
                bInheritHandle: 0,
            };
            // SAFETY: `sa` and the descriptor it points to outlive the call.
            let created = unsafe {
                ServerOptions::new()
                    .first_pipe_instance(first)
                    .reject_remote_clients(true)
                    .max_instances(1)
                    .create_with_security_attributes_raw(&args.pipe, &mut sa as *mut SECURITY_ATTRIBUTES as *mut c_void)
            };
            first = false;
            match created {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("l911-helper: create pipe: {e}");
                    return 4;
                }
            }
        };

        tokio::select! {
            r = server.connect() => {
                if r.is_err() {
                    let _ = server.disconnect();
                    reuse = Some(server);
                    continue;
                }
            }
            _ = tokio::time::sleep_until(deadline) => return 0,
            _ = parent.exited() => return 0,
        }

        let mut client_pid = 0u32;
        // SAFETY: valid pipe handle, out-pointer to a local.
        let ok = unsafe { GetNamedPipeClientProcessId(server.as_raw_handle() as HANDLE, &mut client_pid) };
        if ok == 0 || client_pid != args.parent {
            eprintln!("l911-helper: rejected client pid {client_pid}");
            let _ = server.disconnect();
            reuse = Some(server);
            continue;
        }

        tokio::select! {
            end = serve_conn(server, &mut state, &mut deadline, idle) => {
                if let ConnEnd::Shutdown = end { return 0; }
            }
            _ = parent.exited() => return 0,
        }
    }
}

async fn serve_conn(pipe: NamedPipeServer, state: &mut State, deadline: &mut Instant, idle: Duration) -> ConnEnd {
    let (rd, mut wr) = tokio::io::split(pipe);
    let mut rd = BufReader::new(rd);
    loop {
        let mut line = String::new();
        let mut limited = (&mut rd).take(MAX_LINE as u64 + 1);
        let read = tokio::select! {
            r = limited.read_line(&mut line) => r,
            _ = tokio::time::sleep_until(*deadline) => return ConnEnd::Shutdown,
        };
        match read {
            Ok(0) | Err(_) => return ConnEnd::Disconnected,
            Ok(_) => {}
        }
        *deadline = Instant::now() + idle;
        let (resp, shutdown) = if line.len() > MAX_LINE {
            (Response::Error { id: 0, code: ErrorCode::BadRequest, message: "line too long".into() }, true)
        } else {
            match serde_json::from_str::<Envelope>(line.trim_end()) {
                Err(e) => (Response::Error { id: 0, code: ErrorCode::BadRequest, message: e.to_string() }, false),
                Ok(env) => {
                    let shutdown = matches!(env.request, Request::Shutdown);
                    let resp = match handle(env.request, state) {
                        Ok(data) => Response::Ok { id: env.id, data },
                        Err((code, message)) => Response::Error { id: env.id, code, message },
                    };
                    (resp, shutdown)
                }
            }
        };
        let mut out = serde_json::to_string(&resp).unwrap_or_default();
        out.push('\n');
        if wr.write_all(out.as_bytes()).await.is_err() || wr.flush().await.is_err() {
            return ConnEnd::Disconnected;
        }
        if shutdown {
            return ConnEnd::Shutdown;
        }
    }
}

fn handle(req: Request, state: &mut State) -> CmdResult {
    match req {
        Request::Ping => Ok(json!({ "protocol": l911_helper::PROTOCOL_VERSION, "elevated": is_elevated() })),
        Request::Shutdown => Ok(json!({})),
        Request::SetPowerPlan { guid } => {
            let target = parse_guid(&guid)?;
            let previous = active_power_scheme()?;
            set_power_scheme(&target)?;
            if state.saved_power_plan.is_none() {
                state.saved_power_plan = Some(previous.clone());
            }
            Ok(json!({ "previous": previous }))
        }
        Request::RestorePowerPlan { guid } => {
            let guid = match guid {
                Some(g) => g,
                None => state
                    .saved_power_plan
                    .clone()
                    .ok_or((ErrorCode::InvalidArgument, "no saved power plan".to_string()))?,
            };
            let target = parse_guid(&guid)?;
            set_power_scheme(&target)?;
            state.saved_power_plan = None;
            Ok(json!({ "restored": guid_to_string(&target) }))
        }
        Request::PurgeStandbyList => purge_standby_list().map(|_| json!({})),
        Request::SetProcessPriority { pid, level } => set_priority(pid, level).map(|image| json!({ "image": image })),
        Request::StartPresentmon { process_name } => {
            if let Some(run) = state.presentmon.take() {
                run.stop();
            }
            let run = crate::presentmon::start(&process_name, state.parent)?;
            state.presentmon = Some(run);
            Ok(crate::presentmon::status_json(&mut state.presentmon))
        }
        Request::StopPresentmon => {
            let was = crate::presentmon::status_json(&mut state.presentmon);
            if let Some(run) = state.presentmon.take() {
                run.stop();
            }
            Ok(json!({ "stopped": was["running"] }))
        }
        Request::SetNvidiaProfile { .. } | Request::RestoreNvidiaProfile => crate::nvidia::disabled(req.name()),
    }
}

// ---------- power plan ----------

fn parse_guid(s: &str) -> Result<GUID, (ErrorCode, String)> {
    let n = normalize_guid(s).ok_or((ErrorCode::InvalidArgument, "invalid guid".to_string()))?;
    let v = u128::from_str_radix(&n.replace('-', ""), 16).map_err(|_| (ErrorCode::InvalidArgument, "invalid guid".to_string()))?;
    Ok(GUID::from_u128(v))
}

fn guid_to_string(g: &GUID) -> String {
    let d = g.data4;
    format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        g.data1, g.data2, g.data3, d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]
    )
}

fn active_power_scheme() -> Result<String, (ErrorCode, String)> {
    let mut p: *mut GUID = null_mut();
    // SAFETY: out-pointer; the returned buffer is freed with LocalFree.
    let r = unsafe { PowerGetActiveScheme(null_mut(), &mut p) };
    if r != 0 || p.is_null() {
        return Err((ErrorCode::Failed, format!("PowerGetActiveScheme failed ({r})")));
    }
    // SAFETY: `p` is a valid GUID allocated by the system.
    let g = unsafe { *p };
    unsafe { LocalFree(p as *mut c_void) };
    Ok(guid_to_string(&g))
}

fn set_power_scheme(g: &GUID) -> Result<(), (ErrorCode, String)> {
    // SAFETY: pointer to a local GUID.
    let r = unsafe { PowerSetActiveScheme(null_mut(), g) };
    if r != 0 {
        return Err((ErrorCode::Failed, format!("PowerSetActiveScheme failed ({r})")));
    }
    Ok(())
}

// ---------- standby list ----------

#[link(name = "ntdll")]
extern "system" {
    fn NtSetSystemInformation(class: i32, info: *mut c_void, len: u32) -> i32;
}

const SYSTEM_MEMORY_LIST_INFORMATION: i32 = 80;
const MEMORY_PURGE_STANDBY_LIST: u32 = 4;

fn purge_standby_list() -> Result<(), (ErrorCode, String)> {
    enable_privilege("SeProfileSingleProcessPrivilege")?;
    let mut cmd = MEMORY_PURGE_STANDBY_LIST;
    // SAFETY: documented information class with a 4-byte command buffer.
    let status = unsafe {
        NtSetSystemInformation(SYSTEM_MEMORY_LIST_INFORMATION, &mut cmd as *mut u32 as *mut c_void, 4)
    };
    if status < 0 {
        return Err((ErrorCode::Failed, format!("NtSetSystemInformation status 0x{:08x}", status as u32)));
    }
    Ok(())
}

fn enable_privilege(name: &str) -> Result<(), (ErrorCode, String)> {
    let wide = to_wide(name);
    // SAFETY: standard token privilege adjustment on our own process token.
    unsafe {
        let mut token: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token) == 0 {
            return Err((ErrorCode::Failed, "OpenProcessToken failed".into()));
        }
        let mut tp: TOKEN_PRIVILEGES = std::mem::zeroed();
        tp.PrivilegeCount = 1;
        let mut la: LUID_AND_ATTRIBUTES = std::mem::zeroed();
        if LookupPrivilegeValueW(std::ptr::null(), wide.as_ptr(), &mut la.Luid) == 0 {
            CloseHandle(token);
            return Err((ErrorCode::Failed, format!("LookupPrivilegeValue({name}) failed")));
        }
        la.Attributes = SE_PRIVILEGE_ENABLED;
        tp.Privileges[0] = la;
        let ok = AdjustTokenPrivileges(token, 0, &tp, 0, null_mut(), null_mut());
        let err = GetLastError();
        CloseHandle(token);
        if ok == 0 || err == ERROR_NOT_ALL_ASSIGNED {
            return Err((ErrorCode::Denied, format!("{name} not held (helper not elevated?)")));
        }
    }
    Ok(())
}

// ---------- process priority ----------

fn set_priority(pid: u32, level: PriorityLevel) -> Result<String, (ErrorCode, String)> {
    // SAFETY: handle is checked and closed on every path.
    unsafe {
        let h = OpenProcess(PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return Err((ErrorCode::Failed, format!("OpenProcess({pid}) failed ({})", GetLastError())));
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        if QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) == 0 {
            CloseHandle(h);
            return Err((ErrorCode::Failed, "QueryFullProcessImageName failed".into()));
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        let file = path.rsplit(['\\', '/']).next().unwrap_or_default().to_string();
        if !priority_target_allowed(&file) {
            CloseHandle(h);
            return Err((ErrorCode::Denied, format!("{file} is not a FiveM/GTA process")));
        }
        let class = match level {
            PriorityLevel::Normal => NORMAL_PRIORITY_CLASS,
            PriorityLevel::AboveNormal => ABOVE_NORMAL_PRIORITY_CLASS,
            PriorityLevel::High => HIGH_PRIORITY_CLASS,
        };
        let ok = SetPriorityClass(h, class);
        CloseHandle(h);
        if ok == 0 {
            return Err((ErrorCode::Failed, "SetPriorityClass failed".into()));
        }
        Ok(file)
    }
}

// ---------- plumbing ----------

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn is_elevated() -> bool {
    use windows_sys::Win32::Security::{TokenElevation, TOKEN_ELEVATION};
    // SAFETY: query on our own token into a correctly sized struct.
    unsafe {
        let mut token: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut e: TOKEN_ELEVATION = std::mem::zeroed();
        let mut len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            &mut e as *mut TOKEN_ELEVATION as *mut c_void,
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        );
        CloseHandle(token);
        ok != 0 && e.TokenIsElevated != 0
    }
}

/// Self-relative security descriptor: full access for the current user's SID only,
/// medium mandatory label so the (non-elevated) launcher can write to the elevated helper's pipe.
struct SecurityDescriptor(PSECURITY_DESCRIPTOR);

impl SecurityDescriptor {
    fn current_user_only() -> Result<Self, String> {
        let sid = current_user_sid()?;
        let sddl = to_wide(&format!("D:P(A;;GA;;;{sid})S:(ML;;NW;;;ME)"));
        let mut psd: PSECURITY_DESCRIPTOR = null_mut();
        // SAFETY: valid SDDL string, out-pointer freed in Drop.
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), SDDL_REVISION_1, &mut psd, null_mut())
        };
        if ok == 0 {
            return Err(format!("ConvertStringSecurityDescriptor failed ({})", unsafe { GetLastError() }));
        }
        Ok(SecurityDescriptor(psd))
    }
}

impl Drop for SecurityDescriptor {
    fn drop(&mut self) {
        // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW.
        unsafe { LocalFree(self.0) };
    }
}

fn current_user_sid() -> Result<String, String> {
    // SAFETY: two-call GetTokenInformation pattern into a u64-aligned buffer.
    unsafe {
        let mut token: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err("OpenProcessToken failed".into());
        }
        let mut len = 0u32;
        GetTokenInformation(token, TokenUser, null_mut(), 0, &mut len);
        let mut buf = vec![0u64; (len as usize).div_ceil(8) + 1];
        let ok = GetTokenInformation(token, TokenUser, buf.as_mut_ptr() as *mut c_void, len, &mut len);
        CloseHandle(token);
        if ok == 0 {
            return Err("GetTokenInformation failed".into());
        }
        let tu = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut s: *mut u16 = null_mut();
        if ConvertSidToStringSidW(tu.User.Sid, &mut s) == 0 {
            return Err("ConvertSidToStringSid failed".into());
        }
        let mut n = 0;
        while *s.add(n) != 0 {
            n += 1;
        }
        let out = String::from_utf16_lossy(std::slice::from_raw_parts(s, n));
        LocalFree(s as *mut c_void);
        Ok(out)
    }
}

struct ParentWatch(HANDLE);

// SAFETY: a process handle may be waited on from any thread.
unsafe impl Send for ParentWatch {}
unsafe impl Sync for ParentWatch {}

impl ParentWatch {
    fn open(pid: u32) -> Self {
        // SAFETY: plain OpenProcess; a null handle means "cannot watch" and is handled below.
        ParentWatch(unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) })
    }

    /// Resolves when the parent process has exited (never, if it could not be opened).
    async fn exited(&self) {
        if self.0.is_null() {
            std::future::pending::<()>().await;
        }
        loop {
            // SAFETY: valid handle owned by self.
            if unsafe { WaitForSingleObject(self.0, 0) } == WAIT_OBJECT_0 {
                return;
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    }
}

impl Drop for ParentWatch {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: handle owned by self.
            unsafe { CloseHandle(self.0) };
        }
    }
}
