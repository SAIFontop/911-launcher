//! Elevated helper with a fixed command list over a named pipe. Spec: docs/SYSTEM.md 1.11.
//!
//! Started by `l911_core::helper::HelperClient` (normally through UAC "runas") as:
//! `l911-helper.exe --pipe \\.\pipe\l911-helper-<token> --parent <launcher pid>`
//!
//! Security model:
//! - the pipe DACL grants access to the current user's SID only, remote clients are rejected,
//!   and the first instance is created with `FILE_FLAG_FIRST_PIPE_INSTANCE` (no squatting);
//! - a connected client is served only if its PID equals `--parent`;
//! - only the variants of `l911_helper::Request` exist; anything else is `bad_request`;
//! - the helper exits after 10 minutes without a request, or when the parent exits.

#[cfg(windows)]
mod nvidia;
#[cfg(windows)]
mod presentmon;
#[cfg(windows)]
mod win;

fn main() {
    let args = match Args::parse(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("l911-helper: {e}");
            std::process::exit(2);
        }
    };
    #[cfg(windows)]
    {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        std::process::exit(rt.block_on(win::serve(args)));
    }
    #[cfg(not(windows))]
    {
        let _ = args;
        eprintln!("l911-helper: Windows only");
        std::process::exit(2);
    }
}

#[derive(Debug)]
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) struct Args {
    pub pipe: String,
    pub parent: u32,
    pub idle_secs: u64,
}

impl Args {
    fn parse(mut it: impl Iterator<Item = String>) -> Result<Args, String> {
        let (mut pipe, mut parent, mut idle_secs) = (None, None, l911_helper::IDLE_TIMEOUT_SECS);
        while let Some(flag) = it.next() {
            let val = it.next().ok_or_else(|| format!("missing value for {flag}"))?;
            match flag.as_str() {
                "--pipe" => pipe = Some(val),
                "--parent" => parent = Some(val.parse::<u32>().map_err(|_| "bad --parent")?),
                "--idle-secs" => idle_secs = val.parse::<u64>().map_err(|_| "bad --idle-secs")?.clamp(1, 3600),
                other => return Err(format!("unknown flag {other}")),
            }
        }
        let pipe = pipe.ok_or("missing --pipe")?;
        if !l911_helper::valid_pipe_name(&pipe) {
            return Err("invalid pipe name".into());
        }
        Ok(Args { pipe, parent: parent.ok_or("missing --parent")?, idle_secs })
    }
}
