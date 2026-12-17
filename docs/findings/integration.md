# Findings — integration session (wave 3)

Real-app run on the user's machine, 2026-12-17. Debug build (`pnpm tauri dev`) with
`L911_DRY_LAUNCH=1`: a debug-only guard in `l911-core::launch` that makes the launch step fail with
"dry run (L911_DRY_LAUNCH): would start …" instead of starting `FiveM.exe`. Release builds ignore the
variable (`cfg!(debug_assertions)`). FiveM and GTA V were **never started**; no game file was
written (the only file steps that ran were `core.game_check`, `servers.status`, `core.build`, which
read). Driver: `ui/src/features/play/tools/real-run.mjs` (Playwright over WebView2 CDP), which clicks
the real PLAY button and records both the backend `preflight://step` events and the Play store's UI
steps. Screens: `docs/screens/integration/` (1280×760).

Setup seen: FiveM found at `%LOCALAPPDATA%\FiveM`, 17 builds in the game cache, default build 3258.
Server used: **LIGA DAS TROPAS** (vRP, BR, `104.234.119.157:30120`, ~2000/2048 players), the first
server the launcher picked from the live list. Mods / repair sections register no preflight step yet.

## 1. PLAY, full run (stopped at launch by the dry-run guard)

Times are ms after the click.

| ms | backend step (`preflight://step`) | status / detail | UI step |
|---|---|---|---|
| 183 | — | — | phase `checking` |
| 319 | `JoinRequested` event (target `104.234.119.157:30120`) | | |
| 321 → 392 | `core.game_check` (order 10) | running → ok | game |
| 435 → 1463 | `servers.status` (order 20) | running → ok `players:2001/2048` | server |
| 1584 → 1631 | `core.build` (order 30) | running → ok `build:3258` | build |
| 1708 | — | — | mods, profile, cache → **skipped** (no step registered) |
| 1708 → 1904 | `perf.session_tweaks` (order 70) | running → skipped `no session tweaks` | performance; phase `applying` |
| 1977 → 2095 | `core.launch` (order 80) | running → **failed** `core.launch_failed: … dry run … would start …\FiveM.exe fivem://connect/104.234.119.157:30120` | launch; phase `launching` |
| 2150 | rollback | `core.build`, `servers.status`, `core.game_check` → `rolled_back` | |
| 2164 | — | — | phase `ready`, toast "Launch stopped" |

Whole pipeline up to launch: ~2.0 s; the server status query is ~1.0 s of it.

## 2. Cancel during the server step

Cancel clicked at ~1.1 s while `servers.status` was running. Core log: "preflight cancel requested",
"preflight cancelled, rolling back step=servers.status". Events: `servers.status` → `rolled_back`
detail `cancelled`, then `core.game_check` → `rolled_back`. UI back to `ready` at 1190 ms (it does not
wait for the rollback events, which arrived at 1281 ms). No error toast (`core.preflight_cancelled`
is silent). Cancel after the launch step started returns `false` (covered by
`cancel_is_refused_once_launch_started`); the UI shows "Too late to cancel".

## 3. Game already running → confirm

A stand-in process named `FiveM.exe` (a renamed copy of Windows `PING.EXE`, in the session
scratchpad, stopped afterwards) made `core.game_check` fail with `core.game_running`. The UI turned
that into the confirm dialog (`06-confirm-game-running.png`), game step `warn`.

- **Cancel** in the dialog: UI back to `ready` with no core call (no PLAY was in flight). An earlier
  build sent `core_preflight_cancel` with the old session id here, got `false` and left the UI stuck
  on "Too late to cancel"; fixed in `launcher-source.ts` (`inFlight`).
- **Join from the game**: second `servers.join(key, allowRunning=true)`; `core.game_check` →
  `warning` `joining_running_game`, then the same steps as §1 (server ok 2002/2048, build ok 3258,
  perf skipped, launch refused by the dry-run guard, rollback, `ready`).

## 4. Notifications (`07-notifications.png`)

Events were emitted on the app's real event bus with the exact payload shapes of the producers
(servers `Notify` `server_change` / `slot_free`, crash `CrashDetected`), because no real server change,
queue slot or crash happened during the run. The UI path from `l911://event` onwards is the real one
(mapping, name lookup, toasts, popover). Not seen live: a real crash dump, a real `slot_free`.

## 5. Observations (not fixed here)

- Hero player count (`1937/2048`, from the list query) lags the preflight detail (`2001/2048`).
  It refreshes with the servers list; harmless.
- During the server step the READY panel highlights "Crashes": `READINESS_STEP.crashes = "server"`
  in `features/play/readiness.ts` (wave-1 design). Fine if intended.
- `Notify` events emitted before the UI subscribes (e.g. startup `journal_recovered`) are not shown.
  The notification list lives in the UI (localStorage); a core-side backlog would be needed to show
  them.
- `run_in_tray` defaults to `true`, so the window's X hides to the tray (as SYSTEM.md 1.1 says). The
  tray menu language is read at start, so a language change shows in the tray after a restart.
