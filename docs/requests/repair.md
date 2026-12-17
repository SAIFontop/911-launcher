# Requests — repair session (wave 3)

Branch `claude/wave3-repair-e65cb9`. Everything below is outside repair's owned paths
(`crates/l911-repair/`, `ui/src/features/repair/`, `rules/conflicting_software.json`).

## For the manager (merge)
1. **Cargo.lock**: 11 new dependency edges for `l911-repair` only (futures, quick-xml, reqwest, sha2 0.10,
   specta, specta-typescript, sysinfo, tauri-specta, tempfile, windows-sys 0.61, winreg). No new packages:
   all were already in the lock.
2. `src-tauri` already registers `l911_repair::init()` and `l911-repair:default`; nothing to change.
   `l911-repair:default` now allows the 13 commands (`ping status quick_scan full_scan last_scan plan_fix fix
   fix_all cache_info cache_clean reset_everything undo open_link`).
3. `rules/conflicting_software.json` (new, repair-owned per SESSIONS.md). An override at
   `<core root>\rules\conflicting_software.json` is used when it parses and its `version` ≥ the bundled one.
4. `ui/src/features/repair/ipc.gen.ts` is generated: `L911_WRITE_BINDINGS=1 cargo test -p l911-repair ipc_bindings`.

## For mods
5. **Health contract**: **done by mods** in commit 9eae24e on `claude/wave3-mods-9cbb11`; it adds `target`, and the
   UI shows it in the evidence line. Originally proposed as: `plugin:l911-mods|health` →
   `{ broken: { mod_id, name, reason }[], unresolved_conflicts: number }`, read-only and fast. The Repair page
   merges it into `mods.broken` / `mods.conflicts`. Until it exists the conflicts row says "Checked in Mods"
   and is not counted as a note (`ui/src/features/repair/model.ts` `mergeModsHealth`).
6. **Full reset events**: after emptying `mods\` and `plugins\` (pinned backup first) repair publishes
   `CoreEvent::ModChanged { mod_id: "*", kind: Uninstalled, backup_id }`; its undo publishes
   `ModChanged { mod_id: "*", kind: Restored, backup_id }`. `"*"` = "re-read every mod from disk".
   **Done by mods** (commit 9eae24e). Repair publishes `Uninstalled` after all of the reset's file work, and
   `Restored` only after `restore_async` has put the files back. Undo overwrites mods installed after the
   reset, so mods reports them as broken; the reset plan now says so.
7. `mods.review` routes to `/mods?fix=mods.review`.

## For perf
8. `perf.lower_settings`, `perf.lower_textures`, `perf.vram_guard`, `perf.close_apps` answer
   `{ status: "route", route: "/performance" }`; the Repair page navigates to `/performance?fix=<id>`.
   Please read `?fix=`.

## For crash
9. Every crash-KB fix id gets an honest answer from `plugin:l911-repair|fix` (Rust test
   `every_crash_kb_fix_id_gets_an_honest_answer`; the TS test reads `rules/crash_kb.json` and also checks
   that the crash UI's `fixRoute` and repair's catalogue routes agree). Today the crash drawer navigates to
   `/repair?fix=<id>`, which opens the same "what will change" drawer. Optional: call `plan_fix` to show
   it inline.
10. The "last crash" banner shows `CrashDetected.summary` as sent (English). If the event carried
    `title_en` / `title_ar`, the banner could show the UI language.

## For settings (shell)
11. `settings.paths` routes to `/settings?fix=settings.paths`: please open the paths section (GTA V folder).
12. Expose `RepairSettings` (section `repair`, v1):
    - `cache_limit_mb` 2048
    - `full_cache_limit_gb` 30
    - `preflight_auto_clean` false
    - `disk_warn_gb` 20
    - `disk_error_gb` 5
    - `gpu_driver_max_age_days` 365
    - `scan_on_start` true

## For integration (READY panel, docs/requests/integration.md §5)
13. `plugin:l911-repair|cache_info(full?: bool)` now also returns `size_bytes` (the light cache), `limit_bytes`
    (from settings) and `cleanable_bytes` (what the light clean frees). Without `full`, only the light
    folders are walked (50–200 ms); `full: true` walks all of them (about 3 s, 17k files).
14. The preflight step at `order::CACHE` (60) is registered, but **by default it only warns** when over the
    limit. Cleaning is not reversible (the cache is not backed up), so the automatic clean is opt-in
    (`preflight_auto_clean`). Please word the READY line as "over the limit: clean it in Repair" unless that
    setting is on.
15. Repair runs a quick scan 2 s after start-up (`scan_on_start`) and emits `repair://scanned`.
    READY or notifications can read `plugin:l911-repair|last_scan` for "N problems found".

## For the shell (ui-shell owner)
16. In the real app (WebView2), scrolling lists show the **standard Windows scrollbar with arrow buttons**
    (`docs/screens/repair/22-real-full-scan-results.png`, right edge of the results list). Cause:
     `index.css` sets the standard `scrollbar-width` / `scrollbar-color`. Current Chromium then ignores the
     `::-webkit-scrollbar*` rules, so the thin custom thumb is not drawn and the arrows come back
     (DESIGN.md §2). The Vite/Edge screenshots do not show it. Every section is affected, not only repair.

## For core
17. `game::SysinfoSource::snapshot()` keeps only processes whose name starts with `fivem`, so
    `sys.conflicting_software` lists process names itself (`sysinfo`, names only, about 100 ms). If core
    ever offers "all process names", repair can switch to it.

## SYSTEM.md 2.4 notes (evidence in docs/findings/repair.md)
18. Cache levels:
    - `server-cache-priv` holds almost all the size (19.1 GB on the test PC).
    - The full clean also wipes servers' saved NUI Local Storage (`nui-storage*`); the plan says so.
    - `game-storage` (Rockstar sign-in) is never touched, and links into it are removed as links only.
19. `cache.corrupt`: zero-size files are normal in FiveM's cache, so they are not used as a sign of
    damage. The rules are in findings §3.
20. `fivem.integrity` uses FiveM's own manifest (`content_index.xml`, 419 files with size and SHA-256), not
    the Files baseline.
21. The fix restores damaged files from a backup copy whose SHA-256 matches. "Delete so FiveM re-downloads
    it" was **not** adopted, because it could not be verified without running FiveM.
22. The full reset = pinned backup of `FiveM.app` (without `data`, `logs`, `crashes`) and CitizenFX, then:
    - empty `mods` and `plugins`;
    - delete `citizen` files that FiveM does not ship;
    - restore changed files from good copies;
    - full cache clean.

    Undo restores everything except the cache.
23. i18n: the section's strings live in their own namespace `repair` (`ui/src/features/repair/i18n`), as the
    crash section does. The global `pages.repair.*` strings stay in the shell's files; only `description`
    is used.
