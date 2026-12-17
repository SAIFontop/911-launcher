# PresentMon sidecar

Frame-time capture for the performance section (SYSTEM.md 2.6). Run **only** by the elevated helper
(`crates/l911-helper/src/presentmon.rs`), because live ETW capture needs admin rights.

## Pin
| | |
|---|---|
| Project | Intel PresentMon — https://github.com/GameTechDev/PresentMon |
| Licence | MIT (Copyright © 2017-2024 Intel Corporation) |
| Version | **2.6.1** (released 2026-12-04) |
| Asset | `PresentMon-2.6.1-x64.exe` (console capture tool, 980 320 bytes) |
| URL | https://github.com/GameTechDev/PresentMon/releases/download/v2.6.1/PresentMon-2.6.1-x64.exe |
| SHA-256 | `809c339627136cb618b1c702a330045614d90bed42a9a4c74f0d817d8142845a` (= GitHub's asset digest) |
| Signature | Authenticode, *Intel Corporation*, valid |

The same version and hash are compiled into the helper (`l911_helper::PRESENTMON_*`); the helper
refuses to start any other file, so bumping the version means changing both.

## Get it
```powershell
powershell -ExecutionPolicy Bypass -File sidecars/presentmon/fetch.ps1            # binary only
powershell -ExecutionPolicy Bypass -File sidecars/presentmon/fetch.ps1 -WithTestTrace
```
Downloads into `sidecars/presentmon/bin/` (git-ignored), checks SHA-256 and the Intel signature.
`-WithTestTrace` also fetches Intel's recorded trace `Tests/Gold/test_case_5.etl`
(SHA-256 `001a0e76bde26a189e723b30a89187b596999a3c850d204ce5129e9a1d861744`) used by
`cargo test -p l911-helper` to run the real binary end-to-end without elevation.

## Where the helper looks
1. `<helper dir>\presentmon\PresentMon-2.6.1-x64.exe` — **packaged layout** (manager: bundle it as a
   resource next to `l911-helper.exe`, see `docs/requests/perf.md`);
2. `<helper dir>\PresentMon-2.6.1-x64.exe`;
3. debug builds only: `sidecars/presentmon/bin/`.

## How it runs
```
PresentMon-2.6.1-x64.exe --process_name FiveM_b3258_GTAProcess.exe --output_stdout
  --no_console_stats --session_name L911PresentMon --stop_existing_session
```
- stdout CSV (default 2.6.1 columns: `TimeInMs`, `MsBetweenPresents`, …) is forwarded line by line to
  `\\.\pipe\l911-presentmon-<launcher pid>`, which the launcher creates; the helper checks the pipe's
  server PID is its parent.
- Stopped by `StopPresentmon`, by helper exit (kill-on-close job object), and the ETW session is closed
  with `--session_name L911PresentMon --terminate_existing_session`.
- Fixtures produced by this exact binary from `test_case_5.etl` (default, `--v1_metrics`,
  `--v2_metrics`) are in `crates/l911-perf/tests/data/`.
