# Requests from the performance section (wave 2)

Things outside `crates/l911-perf/`, `sidecars/presentmon/`, `ui/src/features/performance/`, the helper's
PresentMon/NVIDIA commands and `src-tauri/capabilities/overlay.json` that the section needs. Ordered by
importance.

## For the manager

1. **Overlay page in the production build.** The overlay window loads
   `src/features/performance/overlay.html` (a second Vite entry, kept out of the main bundle). Vite dev
   serves it as is; `vite build` only emits it when it is an input. Please add to `ui/vite.config.ts`:
   ```ts
   build: {
     target: "es2022",
     chunkSizeWarningLimit: 900,
     rollupOptions: {
       input: {
         main: fileURLToPath(new URL("./index.html", import.meta.url)),
         overlay: fileURLToPath(new URL("./src/features/performance/overlay.html", import.meta.url)),
       },
     },
   },
   ```
   Without it the overlay window opens blank in release builds (debug/dev works).
2. **Bundle PresentMon beside the helper.** The helper looks for `PresentMon-2.6.1-x64.exe` in
   `<helper dir>\presentmon\`, then `<helper dir>\`, then (debug only) `sidecars\presentmon\bin\`.
   `sidecars/presentmon/fetch.ps1` downloads it (SHA-256 + Intel signature checked) into the git-ignored
   `bin\`. Release packaging needs: run `fetch.ps1` in CI, then a `bundle.resources` entry
   `"../sidecars/presentmon/bin/PresentMon-2.6.1-x64.exe": "presentmon/PresentMon-2.6.1-x64.exe"` in
   `src-tauri/tauri.conf.json`, and the helper installed in the same resource dir. The helper refuses any
   file whose hash differs from `l911_helper::PRESENTMON_SHA256`, so an updated PresentMon needs both pins
   changed (README table + const).
3. **`Cargo.lock` changed** (unavoidable). `l911-perf`: `rusqlite 0.37 (bundled)` (same as crash/servers —
   only one `libsqlite3-sys` can exist), `sysinfo 0.37` (same as core), `nvml-wrapper 0.13`,
   `global-hotkey 0.11`, `blake3 1.8`, Windows: `winreg 0.56`, `windows-sys 0.61`; dev `tempfile`.
   `l911-helper`: `sha2 0.10`, `windows-sys` feature `Win32_System_JobObjects`. Worth moving the shared
   ones to `[workspace.dependencies]` at merge.
4. **i18n namespace.** Like crashes, the section ships its strings in
   `ui/src/features/performance/i18n/{en,ar}.json` (namespace `perf`, registered with
   `addResourceBundle`, own parity/usage test `perf-i18n.test.ts`) because `i18n.test.ts` requires every
   `t("…")` key in the shared files. Merge them into `en.json`/`ar.json` later if you prefer one place.
5. **Test binaries need the Common-Controls v6 manifest** (same issue the crash section reported):
   `crates/l911-perf/build.rs` embeds `test-manifest.xml`. A workspace-level fix would help every crate.
6. **Screens script.** `ui/src/features/performance/tools/screens.mjs` takes the perf screenshots (Vite on
   port 5181). Fold it into `ui/scripts/screens.mjs` if you want one script.

## For SYSTEM.md (spec corrections, see `docs/findings/perf.md`)

1. **PresentMon data path.** `HelperClient::start_presentmon` returns `()`, so frames cannot come back
   over the request pipe. Implemented: the launcher serves `\\.\pipe\l911-presentmon-<launcher pid>`
   (first instance, before the request); the elevated helper connects as a client, checks that the
   pipe's server PID is its parent, and forwards PresentMon's CSV lines. PresentMon runs with
   `--session_name L911PresentMon`, in a kill-on-close Job object, from an exe handle held open with
   read-only sharing after the hash check (no swap between check and spawn).
2. **Elevation.** Live ETW capture needs admin or membership of *Performance Log Users*. With the helper
   this is one UAC prompt per launcher session; the helper is kept alive with a ping every 120 s while
   capturing (it exits after 10 idle minutes and PresentMon dies with it). Adding the user to
   *Performance Log Users* would remove the prompt — a system change, not done; could be an opt-in in
   Settings.
3. **Power plan on Modern Standby laptops.** This machine (S0 only) has High performance / Ultimate
   hidden and uses the Balanced plan with the "Best performance" power-mode overlay. `win.power_plan`
   counts Balanced + Best performance as already applied (no switch, nothing to revert); otherwise it
   switches to High performance (Ultimate when present) through the helper and restores the previous
   scheme on exit.
4. **NVIDIA driver profile (`nv.profile`) is disabled in this build** with the reason shown in the UI and
   returned by the helper (`core.not_implemented`): NvAPI DRS writes go through undocumented function
   IDs; without a reliable way to read back and restore the exact previous values it stays off rather
   than risk leaving the driver profile changed.
5. **HAGS** is notice-only (reboot required): shown with its state, never changed.
6. **CPU temperature** is not exposed by Windows without a vendor sensor driver (only the ACPI thermal
   zone, which is not the CPU package). `cpu_temp` stays `null`; the UI shows "—".
7. **`perf.db`** follows the spec tables (`benchmarks`, `tweaks_log`) plus `vram_samples(id, at,
   estimate_mb, observed_mb)` for the VRAM learning factor.
8. **Fair comparison** = same scene label, same server key, within `fair_window_minutes` (default 120),
   ≥ 600 frames each; below 3 % difference = "no real difference".

## For other sections

- **files (schemas):** `schemas/gta5_settings.json` does not exist yet. When it does, each key can carry
  `"vram_mb": [per level…]` (MB at 1080p); `l911-perf` reads it (resource dir `schemas/`) and falls back
  to its built-in table. `visualsettings.dat` light-effect keys are listed in
  `crates/l911-perf/src/tweaks.rs` (`LIGHT_EFFECT_KEYS`) if the schema wants a "light effects" category.
- **servers:** the overlay has a Ping cell showing "—". If the servers section measures in-game ping
  (or the server's endpoint RTT) and publishes it on the bus, the overlay can show it.
- **profiles (wave 3):** auto-tune saves the chosen configuration in settings section `perf_auto`
  (`AutoProfile { values }`). Please import it as the built-in "Auto" profile.
- **settings:** `PerfSettings` (section `perf`) has `close_apps`, `relaunch_closed_apps`, `auto_live`,
  `overlay_auto`, hotkeys, `benchmark_scene`, `fair_window_minutes`, `autotune_target_low1`. The perf
  page reads them; editing them belongs in the Settings page (hotkeys re-register on next start).
