//! End-to-end: the real `l911-helper` binary, started unelevated, driven through `l911_core::helper::HelperClient`.
#![cfg(windows)]

use l911_core::helper::{HelperClient, HelperLaunch, PriorityLevel};
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn exe() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_l911-helper"))
}

fn presentmon_fetched() -> bool {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../sidecars/presentmon/bin").join(l911_helper::PRESENTMON_EXE);
    if !p.is_file() {
        eprintln!("PresentMon start not exercised: run sidecars/presentmon/fetch.ps1");
    }
    p.is_file()
}

fn active_scheme() -> Option<String> {
    let out = std::process::Command::new("powercfg").arg("/getactivescheme").output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    text.split_whitespace().find_map(l911_helper::normalize_guid)
}

#[tokio::test(flavor = "multi_thread")]
async fn fixed_commands_over_the_pipe() {
    let client = HelperClient::new(exe(), HelperLaunch::Unelevated);
    let info = client.ping().await.unwrap();
    assert_eq!(info.protocol, l911_helper::PROTOCOL_VERSION);

    // NVIDIA profile: disabled in this build, with the reason.
    for e in [
        client.set_nvidia_profile(Default::default()).await.unwrap_err(),
        client.restore_nvidia_profile().await.unwrap_err(),
    ] {
        assert_eq!(e.code(), "core.not_implemented", "{e}");
        assert!(e.to_string().contains("disabled in this build"), "{e}");
    }

    // PresentMon: only game process names…
    let e = client.start_presentmon("explorer.exe").await.unwrap_err();
    assert!(e.to_string().contains("denied"), "{e}");
    // …only when the launcher (this test process = the helper's parent) listens for the CSV…
    let e = client.start_presentmon("FiveM_b3258_GTAProcess.exe").await.unwrap_err();
    assert!(e.to_string().contains("not listening"), "{e}");
    // …then the pinned binary really starts. Unelevated, ETW refuses and PresentMon's own message comes back.
    if presentmon_fetched() {
        let data = tokio::net::windows::named_pipe::ServerOptions::new()
            .first_pipe_instance(true)
            .create(l911_helper::presentmon_data_pipe(std::process::id()))
            .unwrap();
        let accept = tokio::spawn(async move {
            data.connect().await.unwrap();
            data
        });
        match client.start_presentmon("FiveM_b3258_GTAProcess.exe").await {
            Ok(()) => assert!(info.elevated, "live capture can only start elevated"),
            Err(e) => {
                assert!(!info.elevated, "{e}");
                assert!(e.to_string().contains("PresentMon exited"), "{e}");
                assert!(e.to_string().contains("access denied"), "PresentMon's own reason is passed on: {e}");
            }
        }
        let _ = accept.await;
    }
    client.stop_presentmon().await.unwrap();

    // Priority: refused for non-FiveM processes (our own test binary)…
    let e = client.set_process_priority(std::process::id(), PriorityLevel::High).await.unwrap_err();
    assert!(e.to_string().contains("denied"), "{e}");
    // …accepted for a process whose image name starts with FiveM.
    let dir = tempfile::tempdir().unwrap();
    let fake = dir.path().join("FiveM_b3258_GTAProcess.exe");
    std::fs::copy(exe(), &fake).unwrap();
    let pipe = l911_core::helper::new_pipe_name();
    let mut child = std::process::Command::new(&fake)
        .args(["--pipe", &pipe, "--parent", &std::process::id().to_string(), "--idle-secs", "30"])
        .spawn()
        .unwrap();
    client.set_process_priority(child.id(), PriorityLevel::AboveNormal).await.unwrap();
    client.set_process_priority(child.id(), PriorityLevel::Normal).await.unwrap();
    let _ = child.kill();
    let _ = child.wait();
    assert!(client.set_process_priority(u32::MAX - 3, PriorityLevel::High).await.is_err());

    // Power plan: re-activating the scheme that is already active changes nothing.
    if let Some(active) = active_scheme() {
        let previous = client.set_power_plan(&active).await.unwrap();
        assert_eq!(previous, active);
        client.restore_power_plan(None).await.unwrap();
    }
    assert!(client.set_power_plan("not-a-guid").await.is_err());

    // Standby purge needs admin: unelevated → denied; elevated test runner → ok.
    match client.purge_standby_list().await {
        Ok(()) => assert!(info.elevated),
        Err(e) => assert!(!info.elevated && e.to_string().contains("denied"), "{e}"),
    }

    // Survives a helper restart (idle exit simulated by shutdown).
    client.shutdown().await;
    assert_eq!(client.ping().await.unwrap().protocol, l911_helper::PROTOCOL_VERSION);
    client.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn foreign_client_pid_is_rejected() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let pipe = l911_core::helper::new_pipe_name();
    // Parent is some other PID (4 = System): our connection must be dropped unanswered.
    let mut child = std::process::Command::new(exe())
        .args(["--pipe", &pipe, "--parent", "4", "--idle-secs", "5"])
        .spawn()
        .unwrap();
    let start = Instant::now();
    let mut client = loop {
        match tokio::net::windows::named_pipe::ClientOptions::new().open(&pipe) {
            Ok(c) => break c,
            Err(_) if start.elapsed() < Duration::from_secs(10) => tokio::time::sleep(Duration::from_millis(50)).await,
            Err(e) => panic!("{e}"),
        }
    };
    let _ = client.write_all(b"{\"id\":1,\"cmd\":\"ping\"}\n").await;
    let mut buf = [0u8; 64];
    let n = tokio::time::timeout(Duration::from_secs(5), client.read(&mut buf)).await.unwrap().unwrap_or(0);
    assert_eq!(n, 0, "no answer to a foreign client");
    // The helper keeps serving after the rejection (the instance is reused, not lost).
    drop(client);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(child.try_wait().unwrap().is_none(), "helper must survive a rejected client");
    let again = tokio::net::windows::named_pipe::ClientOptions::new().open(&pipe);
    assert!(again.is_ok(), "pipe must accept a new connection after a rejection: {again:?}");
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn exits_when_idle_and_rejects_bad_args() {
    let pipe = l911_core::helper::new_pipe_name();
    let mut child = std::process::Command::new(exe())
        .args(["--pipe", &pipe, "--parent", &std::process::id().to_string(), "--idle-secs", "1"])
        .spawn()
        .unwrap();
    let start = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().unwrap() {
            break s;
        }
        assert!(start.elapsed() < Duration::from_secs(10), "helper did not exit when idle");
        std::thread::sleep(Duration::from_millis(100));
    };
    assert!(status.success());

    for args in [vec!["--pipe", r"\\.\pipe\evil", "--parent", "1"], vec!["--parent", "1"], vec!["--pipe", &pipe]] {
        let s = std::process::Command::new(exe()).args(&args).status().unwrap();
        assert_eq!(s.code(), Some(2), "{args:?}");
    }
}
