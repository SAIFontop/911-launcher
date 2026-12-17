# Findings — packaging session (wave 4)

Branch `claude/wave4-packaging-cec5f2`. Windows 11 Home 26300, non-elevated shell, 2026-12-17.
No UAC prompt was triggered, FiveM was never started, and nothing in the FiveM / GTA folders was
written. One read-only exception is listed in §8.

## 1. How to build

| Build | Command | Output |
|---|---|---|
| **Full** (local default, bundles gtaformats/CodeWalker) | `pnpm package` = `powershell -ExecutionPolicy Bypass -File scripts\package.ps1` | `target\package\out\full\911 Launcher_<ver>_x64-setup.exe` (+ `.sig`) |
| **Distributable** (no gtaformats/CodeWalker) | `pnpm package:dist` = `… scripts\package.ps1 -Variant distributable` | `target\package\out\distributable\…-setup.exe` (+ `.sig`) |
| Verify an installer | `powershell -ExecutionPolicy Bypass -File scripts\verify-install.ps1 [-Variant distributable]` | console + `%TEMP%\l911-install-test-<variant>\{install,report}.json`, screenshots in `docs\screens\packaging\` |

`package.ps1` runs these steps in order:
1. **PresentMon**: `sidecars\presentmon\fetch.ps1` checks the SHA-256 pin and Intel's Authenticode signature.
2. **Helper**: `cargo build --release -p l911-helper`.
3. **gtaformats** (full build only): self-contained, framework-only trim, compressed. Then the offline test
   suite runs **against the published exe** (`GTAFORMATS_EXE`; `RealInstallTests` are excluded).
4. **Licence list**: `scripts\gen-licenses.mjs`.
5. **Staging**: everything goes into `target\package\stage-<variant>\`.
6. **Overlay config**: `target\package\tauri.<variant>.conf.json` holds `bundle.resources` (one entry per
   staged file) and `createUpdaterArtifacts`.
7. **Build**: `pnpm tauri build --ci --config <overlay> [--features distributable]`, with `L911_GIT_SHA` and
   `L911_BUILD_DATE` set for the About screen. The updater key is read from
   `%USERPROFILE%\.l911\updater.key`.

**A plain `pnpm tauri build` is not a release.** It has no overlay, so the installer comes out without
the helper, PresentMon, gtaformats and the licence list. The resources live only in the overlay on
purpose: `tauri-build` checks that every resource file exists at *compile* time. If they were in
`tauri.conf.json`, every `cargo clippy`, `cargo test` and `tauri dev` would need the release binaries
built first.

## 2. Installed layout (verified, full build)

Per-user NSIS (`installMode: currentUser`): no elevation, HKCU uninstall key, default folder
`%LOCALAPPDATA%\911 Launcher`. On Windows, Tauri's resource dir **is** the install folder, so every
component sits where the existing code already looks for it:

```
launcher-911.exe                    app (cargo binary name; perf's process filter already knows it)
l911-helper.exe                     resource → next to the app = HelperClient::default_exe()
presentmon\PresentMon-2.6.1-x64.exe resource → <helper dir>\presentmon\ = helper's locate_exe() 1st choice
gtaformats.exe                      resource → next to the app = l911_files::sidecar::find_exe()
strings.txt, ShadersGen9Conversion.xml, CodeWalker-Notice.txt   next to gtaformats.exe (CodeWalker reads them from its own folder)
licenses\third-party.json           app_licenses (About)
licenses\THIRD-PARTY-NOTICES.txt    every package's LICENSE/NOTICE text (About → "Full licence texts")
uninstall.exe
```

**Helper: resource, not `externalBin`.**
- `externalBin` is meant for shell-plugin sidecars. It requires the `-x86_64-pc-windows-msvc` file suffix.
- The helper is not spawned through the shell plugin. Core launches it with `ShellExecute runas`, from the
  path next to the app.
- A plain resource lands in exactly that path, unrenamed.
- The same reasoning applies to gtaformats: it is spawned with `tokio::process`, and the files request (§2)
  had already planned for "next to the app exe".

**Fix needed for an honest installed layout** (`crates/l911-files/src/sidecar.rs`):
- `find_exe()` fell back to the repo's `sidecars/gtaformats/dist` path, compiled in through
  `CARGO_MANIFEST_DIR`.
- A release build on the build machine would therefore find gtaformats even when it was not installed. This
  silently breaks the distributable build on this PC.
- That fallback is now debug-only, the same as the helper's PresentMon fallback.

## 3. gtaformats: self-contained, not a .NET runtime check

**Decision: self-contained, `TrimMode=partial`, single file, compressed.** Users need no .NET 10 runtime,
and the installer needs no network step and no runtime detection.

| Publish | gtaformats.exe | Needs on the user's PC |
|---|---|---|
| framework-dependent (previous `dist`) | 5.1 MB | .NET 10 runtime (~30 MB download, admin install) |
| self-contained, untrimmed | 75.0 MB | nothing |
| **self-contained, `partial` trim, compressed** (shipped) | **14.0 MB** | nothing |
| self-contained, `full` trim, compressed | 13.2 MB | nothing (only 0.7 MB smaller; trims CodeWalker itself, so not used) |

**Cost: +8.9 MB on disk versus framework-dependent.** In the LZMA installer, the whole gtaformats payload
(exe + CodeWalker data) costs **7.7 MB**: the full installer is 28.4 MB and the distributable one 20.7 MB
(§6). The framework-dependent build would instead need a separate .NET 10 runtime install (~30 MB
download, admin rights).

Two problems were found and fixed in `sidecars/gtaformats`:
1. **Trim properties must not be global.**
   - `dotnet publish -p:PublishTrimmed=true` also reaches `CodeWalker.Core` (netstandard2.0) and fails with
     NETSDK1124.
   - The properties now live in `gtaformats.csproj`, behind private switches (`GtaformatsTrim`,
     `GtaformatsCompress`).
   - `build.ps1` passes them through new `-Trim partial|full` and `-Compress` options.
2. **Trimming turns off reflection-based System.Text.Json.**
   - `ydr.to_gltf` failed with "JsonTypeInfo metadata for type 'System.Int32' was not provided".
   - Fixed with `JsonSerializerIsReflectionEnabledByDefault=true` in the trimmed configuration.

After both fixes, **24 of 24 offline tests pass against the trimmed exe**. They cover:
- the protocol
- RPF create, list, extract, replace and validate
- META to and from XML
- YTD export
- YDR to glTF
- OIV read

The package script runs this suite on every build. In the installed app, `app_gtaformats_ping` answered
`protocol 1, v0.1.0, codewalker 485d56bec002` from the install folder.

## 4. The two builds (CodeWalker licence still open)

CodeWalker has no licence that allows redistribution (`docs/findings/files.md` §5). This stays **the user's
decision**. The full build is for local use until then.

| | Full | Distributable |
|---|---|---|
| Cargo feature | — | `distributable` |
| gtaformats + CodeWalker data | bundled | **not bundled** |
| About → Components → gtaformats | Ready | "Not in this build" (or "Added by you" if the user put a `gtaformats.exe` next to the app) |
| About → Credits → CodeWalker | terms + "bundled only in local builds" | dimmed, "Not included in this build" |
| Files → RPF archive tab | browser | empty state "Not included in this build" (no raw sidecar error) |
| Files → visualsettings.dat "Create from the game" | available | explained, button hidden (it copies the game's own file out of `update.rpf`) |
| Everything else in Files (tree, editor, visual editors on existing files, backups, diff, baseline) | ✓ | ✓ (none of it needs gtaformats) |

**Correction to the brief.**
- The brief says the visual editors are "off" in the distributable build. Only the parts that really need
  CodeWalker are off.
- The visual editors themselves (`gta5_settings.xml`, `visualsettings.dat`, `fivem.cfg`) read and write text
  files and keep working.
- Turning them off would remove working features for no licence reason.

## 5. Updater

- **Plugin:** `tauri-plugin-updater` 2.14.1. It is registered in `run()` only. The mock-runtime tests run
  without it, and `app_update_check` then answers `disabled` instead of panicking: `app.updater()` panics
  when the plugin is missing, so it is guarded by a managed `UpdaterEnabled` marker.
- **Keys:**
  - The pair was made with `tauri signer generate --ci -p ""`.
  - Private key: `%USERPROFILE%\.l911\updater.key`, empty password, **outside the repo**.
  - Only the public key is in `tauri.conf.json`.
  - An optional `updater.key.password` file next to the key is picked up if the key is ever re-made with a
    password.
  - **Back the private key up.** If it is lost, installed copies cannot accept updates signed with a new key.
- **Endpoint:** the placeholder `https://updates.911launcher.invalid/{{target}}/{{arch}}/{{current_version}}`.
  `.invalid` never resolves (RFC 6761).
- **Verified in the installed app:** `app_update_check` gives `state: unreachable` with the detail
  `error sending request for url (…)`. The About page shows "Server unreachable" with a calm one-line
  explanation (screenshot `about-en.png`).
- **Error classification:** network errors (`Reqwest`, `ReleaseNotFound`, `Network`, `EmptyEndpoints`) count
  as unreachable. Anything else, such as a bad signature or a bad manifest, counts as an error.
- **When checks run:** 30 s after start, then every 6 h (SYSTEM.md 1.12), and from About on demand. A
  background check only notifies the UI (`l911://update-available`) when an update is available.
- **Install:** `app_update_install` downloads and verifies the update (minisign). It refuses with
  `core.game_running` before the download and again just before the handover. It then runs core shutdown and
  hands over to the installer (`windows.installMode: passive`).
  - **Not verified:** there is no update server. Building a local test server, signing a fake update and
    installing over the test install was out of scope.
- **Deviation from SYSTEM.md 1.12:** the spec says "download in the background, apply on exit". What is built
  is **notify, then the user installs from About**. Silent apply-on-exit needs the download kept across the
  session and a shutdown hook; that is a follow-up (see the requests file).
- `bundle.createUpdaterArtifacts: true` is set by the overlay, so every package build signs its installer
  (`…-setup.exe.sig`). Nothing was published anywhere.

## 6. Sizes

| | Full | Distributable |
|---|---|---|
| Installer (NSIS, LZMA) | **28.4 MB** | **20.7 MB** |
| Installed | 60.7 MB, 10 files | 46.3 MB, 6 files |
| `launcher-911.exe` | 41.2 MB | 41.2 MB |
| `gtaformats.exe` + data | 14.5 MB | — |
| `l911-helper.exe` | 0.7 MB | 0.7 MB |
| PresentMon | 0.96 MB | 0.96 MB |
| licences (json + notices) | 3.5 MB (481 packages) | 3.5 MB (478: no .NET entries) |
| Commit stamped | `a8184aff75` | `a8184aff75` |

`launcher-911.exe` is large because of three things:
- the bundled DB-IP databases (9.4 MB gzip, `include_bytes!`)
- the UI (18 MB `ui/dist` before compression, mostly Monaco)
- seven SQLite-backed sections in one binary with LTO

## 7. Licences and About

`scripts/gen-licenses.mjs` collects the third-party packages from three sources:

| Source | How | Count |
|---|---|---|
| Rust | `cargo metadata --filter-platform x86_64-pc-windows-msvc`, normal deps reachable from `launcher-911` and `l911-helper`, without workspace crates | 369 |
| npm | `pnpm --dir ui licenses list --prod` | 109 |
| .NET (full build only) | SharpDX + SharpDX.Mathematics from `project.assets.json`, plus the .NET runtime, MIT | 3 |

Result: **481 packages in the full build**.
- No package has an unknown licence.
- 13 packages carry no licence file, so their declared SPDX licence is printed instead.
- `THIRD-PARTY-NOTICES.txt` is 3.4 MB.

**About screen** (`ui/src/features/about/`, rail entry above Settings, route `/about`):
- **Identity:** version, commit, build date, variant, target and Tauri version.
- **Updates panel.**
- **Three component tiles:** helper (presence only), PresentMon (pin checked by SHA-256) and gtaformats
  (presence, plus a Test button that pings it).
- **Credits:**
  - **DB-IP:** CC BY 4.0. The exact required wording "IP Geolocation by DB-IP" links to db-ip.com in both
    languages; a test pins the wording.
  - **PresentMon:** MIT, Intel.
  - **CodeWalker:** its actual terms, "© 2017–2019 dexyfex, educational purposes only, no licence to
    redistribute".
- **Open source:**
  - a big package count and counts per ecosystem
  - licence bars, with OR-expressions normalised so that `MIT/Apache-2.0` and `Apache-2.0 OR MIT` count as one
  - a searchable drawer with every package
  - "Full licence texts", which opens the notices file

**Links:**
- Links open through `tauri-plugin-opener` **from Rust only**: `app_open_link(id)` accepts a fixed enum of
  six targets. No opener permission is granted to the webview and no URL comes from the UI.
- **Not verified:** clicking the links in the installed app. Doing so would open the user's browser while
  they are away.

The page was checked in English and Arabic (RTL) in the installed app. Brand names and SPDX expressions are
wrapped in `<bdi>` / LRI-PDI so they do not reorder.

## 8. What was and wasn't verified

**Both installers** (full and distributable, commit `a8184aff75`) were tested as follows:
- silent `/S /NS /D=` install into `%TEMP%\l911-install-test-full\app`
- launched with `LOCALAPPDATA` / `APPDATA` pointed at a sandbox
- driven over the WebView2 DevTools port
- killed
- uninstalled with `uninstall.exe /S`

| Check | Result |
|---|---|
| Installer builds, signs (`.sig`) | ✓ |
| Per-user install, no UAC | ✓ |
| `app_info`: release, commit, date, variant | ✓ |
| Helper present at the install path | ✓ **presence only; elevated start NOT exercised** (would need UAC) |
| PresentMon present + SHA-256 pin matches | ✓ (helper's own hash check at spawn not exercised: needs elevation) |
| gtaformats present + **ping answered from the install folder** (full) | ✓ protocol 1, CodeWalker `485d56bec002`, 1.8 s cold start |
| gtaformats reported `excluded`, ping refused with `files.sidecar_missing` (distributable) | ✓ (on the build PC too: no dev-path fallback in release) |
| Licence list served from resources | ✓ 481 (full) / 478 (distributable) |
| Update check → `unreachable`, no crash | ✓ |
| About screenshots en / ar, both builds, + licence drawer | ✓ `docs/screens/packaging/` (`*-distributable.png` for the second build) |
| Uninstall removes all files + HKCU uninstall key | ✓ |

**Window state is in the real profile.**
- Tauri puts the WebView2 profile (`%LOCALAPPDATA%\app.l911.launcher\EBWebView`) and the window-state file
  (`%APPDATA%\app.l911.launcher`) in the **real** per-user folders, through the known-folder API rather than
  the environment variables. They are shared with `tauri dev` runs.
- The verify script saves and restores the window-state file and the UI prefs in localStorage.
- The silent uninstall leaves the WebView2 profile in place, which is NSIS's default without
  "delete app data".

**Read-only exception (GTA files).**
- While measuring trimming, the gtaformats suite was first run once **with** its `RealInstallTests`.
- Those tests open the user's GTA V `update.rpf` and `x64a.rpf` **read-only**: they list, extract into a
  temp folder and convert. They do not write to the GTA folder.
- After that, all packaging runs exclude them.

**Not verified:**
- The files section's "not included in this build" states (RPF tab, visualsettings creation) in the
  running distributable app: opening an RPF needs a GTA path, and the sandbox deliberately has none.
  They are covered by typecheck and by the shared `useGtaformatsUnavailable()` logic (unit-tested).
- The updater install path, with a real signed update.
- Links opening in the browser.
- The elevated helper from the installed path. Running it needs one UAC prompt: open Performance → start a
  live capture in the installed app.
