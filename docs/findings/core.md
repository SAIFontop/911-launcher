# Findings — core session (wave 1)

Inspected **read-only** on the user's machine, 2026-12-17. Nothing under `%LOCALAPPDATA%\FiveM`,
`%APPDATA%\CitizenFX` or the registry was written, moved or deleted. FiveM was **not running** during
the inspection, so process names below come from the files FiveM extracts for its subprocesses
(`FiveM.app\data\cache\subprocess\`) and from `logs\CitizenFX_log_*.log`, not from a live process list.

## 1. Install layout (SYSTEM.md 1.2)

| Item | Spec said | Reality on this machine | Core uses |
|---|---|---|---|
| `FiveM.app` | `%LOCALAPPDATA%\FiveM\FiveM.app` | ✅ exists | same |
| `FiveM.exe` (launcher) | "`FiveM.exe` from the path" | **`%LOCALAPPDATA%\FiveM\FiveM.exe`, i.e. the *parent* of `FiveM.app`**, not inside it. `FiveM.app` has `FiveM.com` and `FiveM_Diag.exe` but no `FiveM.exe`. | `FiveMPaths::fivem_exe = <FiveM.app>/../FiveM.exe` |
| `CitizenFX.ini` | not stated | **`FiveM.app\CitizenFX.ini`** (not in `%APPDATA%\CitizenFX`) | `<FiveM.app>/CitizenFX.ini` |
| `%APPDATA%\CitizenFX` | config dir | ✅ holds `fivem.cfg`, `gta5_settings.xml`, `kvs\`, `kvs_cl2\`, `ros_id.dat`, `ros_idCL2.dat`, `imgui.ini`, `camera_save_structure.xml`, `media_access.json` | same |
| Registry fallback | `HKCU\Software\Classes\fivem\shell\open\command` | ⚠ **does not exist.** `HKCU\Software\Classes\fivem` only has `(default)=FiveM` and `URL Protocol`. The command lives in **`HKCU\Software\Classes\FiveM.ProtocolHandler\shell\open\command`** = `"C:\Users\…\AppData\Local\FiveM\FiveM.exe" "%1"`. The uninstall key (`HKCU\…\Uninstall\*`, `DisplayName=FiveM`) has `InstallLocation=C:\Users\…\AppData\Local\FiveM`. | Fallback order: `fivem\shell\open\command` → `FiveM.ProtocolHandler\shell\open\command` → Uninstall `InstallLocation` (DisplayName exactly `FiveM`). Each gives the dir of `FiveM.exe`; `FiveM.app` = that dir + `\FiveM.app`. |
| Second product | — | **"FiveM for GTAV Enhanced"** is also installed at `%LOCALAPPDATA%\FiveM for GTAV Enhanced\` (own `FiveM.exe`, `products\fivem_gen9`, …) and owns the `cfx://` protocol (`HKCU\Software\Classes\cfx`). It has no `FiveM.app`. | Out of scope for v1 (legacy FiveM only). Its launcher is also called `FiveM.exe`, see §3. |

### `CitizenFX.ini` (exact content, paths shortened)
```
[Game]
IVPath=C:\Program Files\Rockstar Games\Grand Theft Auto V Legacy
PoolSizesIncrease={"AnimStore":8000,...}
DefaultBuild=3258
SavedBuildNumber=3889
UpdateChannel=beta
PureLevel=0
PathCL2=C:\Program Files\Rockstar Games\Grand Theft Auto V Legacy
```
- All keys are in `[Game]`. Keys found: `IVPath`, `PoolSizesIncrease`, `DefaultBuild`, `SavedBuildNumber`, `UpdateChannel`, `PureLevel`, `PathCL2`.
- `IVPath` → `GTA5.exe` and `x64a.rpf` both exist there ✅.
- Extra useful keys not in the spec: `DefaultBuild` (build used when a server does not enforce one), `SavedBuildNumber`, `PureLevel` (client-side value). Core exposes them in `FiveMPaths`.
- `CitizenFX.ini` is rewritten by FiveM itself (mtime = last launch), so it must stay out of the update fingerprint (spec agrees).

## 2. Installed builds (SYSTEM.md 1.2 ⚑)

`FiveM.app\CitizenFX_SubProcess_game_<build>_aslr.bin` exists for:
`1, 1604, 2060, 2189, 2372, 2545, 2612, 2699, 2802, 2944, 3095, 3258, 3323, 3407, 3570, 3751, 3788, 3889`,
plus non-numeric `CitizenFX_SubProcess_game_mtl.bin` and `CitizenFX_SubProcess_chrome.bin`.

**Important:** these `.bin` files are shipped by **every FiveM update** (all share the same mtime as the
DLLs and are all listed in `content_index.xml`). They tell which builds this FiveM client **supports**,
not which builds' game data was **downloaded**. Downloaded build data lives in
`FiveM.app\data\game-storage\` under content-hash names (`update+update.rpf_<sha1>`,
`GTA5.exe_<sha1>`, …, plus a binary `game_files.dat`), which cannot be mapped to a build number
without a hash table. `citizen\platform-<build>\` folders exist for 2060…3889 (also shipped).

- Build `1` and `3889` `.bin` are both 811 616 bytes (identical size to each other — placeholder/stub
  builds). Core filters out builds `< 1000` and reports `3889` as-is.
- Core API: `FiveMPaths::builds` = supported builds (sorted). Preflight step 3 therefore reports
  "build supported by FiveM" and warns only when the build is **not** supported; whether FiveM will
  download data is unknowable from files → it is phrased as an info, not an error.
- **Spec change request:** SYSTEM.md 1.2 row "الـ builds المنزلة" should read "builds supported by the
  installed FiveM", and step 3 cannot predict a download.

## 3. Process names (SYSTEM.md 1.3 ⚑)

From `FiveM.app\data\cache\subprocess\`:
```
FiveM_b3258_GTAProcess.exe       FiveM_b3889_GTAProcess.exe       FiveM_cl2_b3889_GTAProcess.exe
FiveM_ChromeBrowser              FiveM_cl2_ChromeBrowser
FiveM_ROSLauncher                FiveM_cl2_ROSLauncher
FiveM_ROSService                 FiveM_cl2_ROSService
FiveM_DumpServer                 FiveM_cl2_DumpServer
```
and the log line `hello from "C:\Users\…\AppData\Local\FiveM\FiveM.exe"` (the launcher).

- Game: matches spec `FiveM…GTAProcess`, **but** there is a **`cl2` variant** (`FiveM_cl2_b<build>_GTAProcess.exe`,
  second client / `PathCL2`). Without a build (`-b` flag absent) FiveM historically names it
  `FiveM_GTAProcess.exe` (build 1604 default). Core regex:
  `^FiveM_(cl2_)?(?:b(\d+)_)?GTAProcess(\.exe)?$` (case-insensitive) → `build: Option<u32>`, `cl2: bool`.
- Launcher: `FiveM.exe`. The **Enhanced** product's launcher has the same image name; core treats any
  `FiveM.exe` as "FiveM running" (safe side: blocks writes) and records its exe path.
- Helper subprocesses (`FiveM_ChromeBrowser`, `FiveM_ROSLauncher`, `FiveM_ROSService`, `FiveM_DumpServer`)
  only live while the launcher lives; core does not need them for `is_running()`.
- Live verification of names/exit codes while the game runs is still pending (FiveM was closed). The
  watcher's matcher is unit-tested on the names above.

## 4. What changes on a FiveM update (SYSTEM.md 1.8 ⚑)

The last FiveM update on this machine is dated **2026-12-12 18:05**. Files with that mtime:
- every top-level `*.dll` in `FiveM.app` (adhesive, citizen-*, gta-*, rage-*, …), all
  `CitizenFX_SubProcess_*.bin`, `CoreRT.dll`, `FiveM.com`, `FiveM_Diag.exe`, `content_index.xml`;
- `citizen\version.txt` = `1268100116` and `citizen\release.txt` = `38786`;
- `citizen\` contents.

Files **not** changed by that update: `components.json` (mtime = install date 2026-07-28),
`msobj140.dll`, `mspdbcore.dll`, `steam_api64.dll` (install date). `CitizenFX.ini` changes on every launch.

`content_index.xml` is FiveM's own manifest: `<Cache ID="fivereborn" Version="1268100116">` followed
by one `<ContentFile Name=… Size=… SHA1Hash=… SHA256Hash=…>` per file.

Core decision:
- **version** = `citizen\version.txt` (falls back to the `Version` attribute in `content_index.xml`);
  `release.txt` is reported alongside.
- **fingerprint** = BLAKE3 over (relative name + content) of top-level `*.dll` + `components.json`
  + `citizen\version.txt` (spec list + version file). `CitizenFX.ini` excluded.
- Checked at startup and each time FiveM stops running; differing from the stored fingerprint →
  `FiveMUpdated { old_version, new_version }`. First run stores silently.

## 5. Other observations useful to wave 2
- `FiveM.app\data\`: `cache`, `game-storage`, `nui-storage`, `nui-storage-cl2`, `server-cache`,
  `server-cache-cl2`, `server-cache-priv`, `server-cache-priv-cl2` (matches repair 2.4 lists).
- `FiveM.app\logs\CitizenFX_log_<YYYY-MM-DD>T<HHMMSS>.log` (one per launch).
- `FiveM.app\crashes\<uuid>.dmp` + `<uuid>.dmp.gamelog` side files (crash session: note the
  `.gamelog` companion, and some dumps have no `.gamelog`).
- `FiveM.app\plugins\` exists and is empty.
- `FiveM.app\citizen\crash-data.json`, `load_profile.json` exist (crash/perf sessions may want them).

## 6. Updater (SYSTEM.md 1.12) — not wired, TODO
`tauri-plugin-updater` 2.14.1 needs `plugins.updater.pubkey` (a minisign public key) in
`tauri.conf.json`; its `Config` has no optional/unsigned mode, and every update artifact must be
signed with the matching private key. No key exists yet, so the plugin is **not** added.
TODO (manager / release owner):
1. `npx tauri signer generate -w <safe path>/911launcher.key` — keep the private key out of the repo.
2. Put the public key in `plugins.updater.pubkey`, set `endpoints`, add `tauri-plugin-updater` to
   `src-tauri` and `updater:default` to capabilities; set `TAURI_SIGNING_PRIVATE_KEY` in the release build.
3. Consider `require_signed_version` (blocks downgrade replays) from the first signed release.

## 7. Verification log (this session)
- Read-only inspection only: nothing written under `FiveM.app` or `%APPDATA%\CitizenFX`
  (`CitizenFX.ini` mtime unchanged after the app run).
- `cargo test -p l911-core`: 30 unit + 6 preflight integration tests. `cargo test -p l911-helper`:
  5 unit + 3 named-pipe end-to-end tests (real helper process, foreign-PID rejection, idle exit).
  `cargo test -p launcher-911 --test app`: 5 tests (core reachable from a plugin's `setup`, all 7
  pings, typed command payloads, bindings up to date, bus → `l911://event`, section binding pattern).
  All tests use temp dirs.
- `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo build -p launcher-911` OK.
- Real app run (own target dir, isolated WebView2 profile): all seven plugins answered ping;
  `core_status` found FiveM.exe, GTA path valid, 17 builds (1604…3889), channel `beta`; a bad join
  target returned `core.invalid_target`. The app itself wrote only
  `%LOCALAPPDATA%\911Launcher\logs\911launcher.<date>.log` and `state\fivem_fingerprint.json`.
- Not verified here: live game process names / exit codes (FiveM was not running), the elevated
  UAC path of the helper (tests run it unelevated; `purge_standby_list` returns `core.helper_denied`
  unless elevated), and the packaged build.

## 8. Requests for the manager
1. **Spec 1.2 corrections** (section 1): `FiveM.exe` lives next to `FiveM.app`, the protocol command
   is under `FiveM.ProtocolHandler`, and the `.bin` build files are *supported* builds, not downloaded ones.
2. **Packaging**: bundle `l911-helper.exe` next to the app exe (`bundle.externalBin` or resources);
   `HelperClient::default_exe` looks beside the current exe.
3. **Updater signing key** (section 6).
4. **Tray (1.1)** is not implemented in core; `AppSettings.run_in_tray` exists — assign to ui-shell/core wave 2.
5. Per-section SQLite + migrations are left to sections; core provides `dirs.db_file(section)` only.
6. Log file names use the UTC date (tracing-appender) — fine, but noted for the logs viewer.
7. Sections that want typed bindings must add `specta` / `tauri-specta` / `specta-typescript` to their
   own `Cargo.toml` (pattern in `crates/l911-core/README.md` §9) — I did not touch section crates.
8. PresentMon / NVIDIA profile helper commands are typed stubs (`core.not_implemented`); the perf
   session should implement them in `crates/l911-helper` through a coordinated change, since the helper is shared.
9. Confirm live process names (section 3) once FiveM is running.
