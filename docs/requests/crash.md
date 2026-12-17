# Requests from the crash section (wave 2)

Things outside `crates/l911-crash/`, `ui/src/features/crashes/` and `rules/crash_kb.json` that the
crash section needs or touched. Ordered by importance.

## For the manager

1. **`Cargo.lock` changed** (unavoidable): new deps `minidump`, `minidump-processor`, `minidump-unwind`,
   `futures`, `notify 8.2`, `rusqlite 0.37 (bundled)`, `zip 2.4 (deflate)`, `blake3`, `regex`; dev:
   `minidump-synth`, `test-assembler`. Other wave-2 sections probably add `rusqlite`/`notify`/`zip` too —
   consider moving the shared ones to `[workspace.dependencies]` at merge time so only one version is built.
2. **Test binaries need a Common-Controls v6 manifest on Windows.** Any crate test that links `tauri`
   exits with `0xc0000139 STATUS_ENTRYPOINT_NOT_FOUND` (comctl32 `TaskDialogIndirect`). The crash crate
   embeds `test-manifest.xml` via `build.rs` (`/MANIFEST:EMBED /MANIFESTINPUT:`); a workspace-level fix
   (shared manifest + the same two link args) would help every plugin crate.
3. **i18n keys.** The section cannot edit `ui/src/i18n/{en,ar}.json`, and `i18n.test.ts` requires every
   `t("key")` to exist there. The crash UI therefore ships its strings in
   `ui/src/features/crashes/i18n/{en,ar}.json` (namespace `crashes`, own parity test) and adds them with
   `i18next.addResourceBundle` at import. Merge them into the global files later if you prefer one place.
4. **`rules/` delivery.** The crash KB is compiled in (`include_str!`) and can be overridden by
   `<app data>\rules\crash_kb.json` when it is valid and its `version` ≥ the bundled one. Signed rule
   updates (SYSTEM.md 1.x) should write there.
5. **SYSTEM.md §2.5 ⚑ corrections** (see `docs/findings/crash.md`): crashes folder holds `<uuid>.dmp` +
   `<uuid>.dmp.gamelog` (no per-crash JSON); FiveM metadata lives in `citizen\crash-data.json`,
   `data\cache\crashometry`, `data\cache\error-pickup`; logs rotate (crashes older than ~2 weeks have none);
   log names/BEGIN lines are UTC.
6. Spec tables extended (additive): `crashes.short_signature/server_name/report_json/analyzer_version`,
   new `sessions`, `session_mods`, `state`. Please reflect in SYSTEM.md.

## For the mods section (wave 3)

7. `ModChanged{mod_id, kind, backup_id}` has no timestamp and no "full active set". The crash tracker
   keeps the set itself (enable/disable/install/remove) and persists it, but a periodic or on-start
   **`ModsActiveSet{mod_ids, at}`** event (or a `mods.active()` query) would make crash↔mod correlation
   reliable after restarts or changes made while the launcher was closed.

## For the perf section

8. `PerfSample` carries `vram_mb` (used) but not the GPU's **total** VRAM; reports show "VRAM used at
   crash" only. Adding `vram_total_mb` would let KB rule `gpu-vram` use a percentage.

## For repair / settings / system sections

9. **Fix buttons.** KB entries return fix ids (`sys.update_gpu_driver`, `perf.lower_settings`,
   `perf.lower_textures`, `perf.vram_guard`, `repair.cache_clean_light`, `repair.cache_clean_full`,
   `sys.pagefile`, `perf.close_apps`, `sys.disable_overlays`, `mods.review`, `sys.cpu_stability`).
   The crash UI navigates to the owning section with `?fix=<id>`: `perf.*` → `/performance`, `mods.*` →
   `/mods`, `repair.*` and `sys.*` → `/repair` (there is no system page). Those sections should read `fix` and highlight/run the matching action — or expose one
   shared command (e.g. `plugin:l911-repair|fix`) the crash UI can call directly.

## For core

10. `CrashDetected` is published only for crashes caught live (not for the 90-day initial scan), so
    notifications do not fire for old crashes at every start.
11. **Log noise.** The `minidump` crate logs `Cpu context has extra XSTATE that is being ignored` at WARN for
    every thread of every dump (≈300 lines per crash on the first scan). Please add `minidump=error` to the
    core tracing filter.

## For the UI shell

12. Crash strings live in `ui/src/features/crashes/i18n/` (see 3). The section screenshots are made with
    `node ui/src/features/crashes/screens.mjs [outDir] [baseUrl]` against `pnpm dev` (synthetic data only).
