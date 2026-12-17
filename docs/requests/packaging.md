# Requests from the packaging session (wave 4)

Branch `claude/wave4-packaging-cec5f2`. Details are in `docs/findings/packaging.md`. Items are ordered by
what blocks a public release first.

## For the user (decisions)

1. **CodeWalker licence (still open; blocks distributing the full build).**
   - The full installer bundles gtaformats, which contains CodeWalker. CodeWalker gives no right to
     redistribute.
   - The options are:
     - (a) get dexyfex's written permission;
     - (b) ship only `pnpm package:dist` (RPF browser and "create visualsettings.dat from the game" are off;
       everything else works);
     - (c) replace CodeWalker with another library.
   - Until you decide, only the distributable installer should leave this PC.
2. **Update server.**
   - The endpoint is a placeholder (`updates.911launcher.invalid`).
   - To ship updates, choose a host (GitHub Releases or a static bucket) and set
     `plugins.updater.endpoints` in `src-tauri/tauri.conf.json`.
   - Then upload, for each release, `latest.json` plus the `…-setup.exe` and its `.sig` from
     `target\package\out\<variant>\`.
3. **Back up `%USERPROFILE%\.l911\updater.key`.** It is the updater's private signing key, with an empty
   password. If it is lost, installed copies cannot verify future updates. If you would rather have a
   password, re-create the key with one and put the password in `updater.key.password` next to it;
   `package.ps1` reads it.
4. **Code signing (Authenticode).** The installer and exes are unsigned, so SmartScreen will warn on first
   run. Signing needs a certificate you buy; `bundle.windows.certificateThumbprint` or `signCommand` takes it.

## For the manager

5. **Merge notes:**
   - Shared files touched:
     - `src-tauri/**`
     - `scripts/**` (new)
     - root `package.json` (scripts `package`, `package:dist`, `licenses`)
     - `ui/src/app/{nav.ts,router.tsx,Shell.tsx}` (About entry above Settings)
     - `ui/src/i18n/{en,ar}.json` (`nav.about`, `about.*`, `errors.app.*`)
     - `ui/src/lib/build.ts` (new)
     - `ui/src/lib/ipc/core.gen.ts` (regenerated)
     - `Cargo.lock` (`tauri-plugin-updater`, `tauri-plugin-opener`, `sha2` in the app)
   - Section files touched:
     - `crates/l911-files/src/sidecar.rs`: the dev fallback is now debug-only.
     - `sidecars/gtaformats/{build.ps1, src/gtaformats.csproj, tests/Helpers.cs}`: trim and compress options,
       `GTAFORMATS_EXE`.
     - `ui/src/features/files/{RpfBrowser,VisualEditor}.tsx` and `files/i18n/{en,ar}.json`: "not included in
       this build" states.
6. **Ship from `scripts/package.ps1` only.**
   - A bare `pnpm tauri build` produces an installer without the helper, PresentMon, gtaformats and the
     licence list.
   - The resources are kept in a generated overlay config because `tauri-build` checks resource files at
     compile time. Putting them in `tauri.conf.json` would make every `cargo test` need release binaries.
   - A CI job should run `pnpm package:dist`, then `scripts\verify-install.ps1 -Variant distributable`.
7. **Flaky test, not caused by this branch:**
   - `l911-files` `watcher_debounces_and_names_the_writer` failed once in a full `cargo test --workspace`
     run under heavy load.
   - It passed 3 of 3 times when run on its own.
   - The 30 ms writes and the debounce window are timing-sensitive on a busy machine.
8. **`l911-helper` `fixed_commands_over_the_pipe` needs PresentMon fetched.**
   - Without `sidecars\presentmon\bin\PresentMon-2.6.1-x64.exe`, the helper answers "not found beside the
     helper" before it gets to the "not listening" check the test expects. This happens in a fresh worktree.
   - Either run `sidecars\presentmon\fetch.ps1` in CI before tests (`package.ps1` does), or let the test
     accept both answers when the binary is absent.
9. **Disk:** each worktree's `target\debug` grows to about 23 GB, and the C: drive ran out during this wave
   (a build failed with os error 112). Another session has since cleared the caches of the merged
   worktrees. For release work, `scripts\package.ps1` needs about 3 GB in `target\release`.

## For the settings section

10. Settings → "Updates" is still marked as not ready. The check and install now exist (`commands.appUpdateCheck`,
    `appUpdateInstall`, event `UPDATE_EVENT`, all in `core.gen.ts`). Either link that row to `/about`, or reuse
    `ui/src/lib/build.ts` → `checkForUpdate()` there.
11. **Apply on exit (SYSTEM.md 1.12)** is not built yet. Background checks notify the UI
    (`l911://update-available`), and the user installs from About. Silent "download in the background, apply on
    close" needs:
    - the downloaded bytes kept until exit, in `src-tauri/src/update.rs`
    - a step in the `RunEvent::Exit` path that installs them only if the game is not running

## For integration / notifications

12. Listen to `UPDATE_EVENT` (`l911://update-available`, payload `UpdateStatus`) and show one quiet toast or
    notification, "Version X is ready", that links to `/about`. Nothing listens to it yet.

## For files

13. In the distributable build, `gtaformats` is reported as `excluded` by `app_info`. The RPF tab and
    "create visualsettings.dat" now say so (`useGtaformatsUnavailable()` from `@/lib/build`). If other places
    later call the sidecar, such as an RPF entry opened from search, use the same hook instead of showing
    `files.sidecar_missing`.
14. A `gtaformats.exe` the user places next to the app is picked up (`user_supplied`). That is a
    licence-friendly route if the user decides on option 1(b): users fetch CodeWalker builds themselves.
    Documenting it in the UI is a product decision.

## For mods (wave 3, when it ships OIV conversion)

15. OIV and RPF installs go through gtaformats. In the distributable build, check
    `useGtaformatsUnavailable()` (UI) or `l911_files::sidecar::find_exe().is_none()` (Rust), and present the
    OIV path as "not included in this build" rather than failing mid-install.
