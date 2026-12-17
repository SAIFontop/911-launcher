# Findings — repair session (wave 3)

Inspected **read-only** on the user's machine, 2026-12-17. Nothing under `%LOCALAPPDATA%\FiveM`,
`%APPDATA%\CitizenFX`, the GTA folder or the registry was written, moved or deleted. FiveM was **not
running** (no `FiveM*` process). Tests never touch the real cache: they build temp folders that mirror
the layout below.

## 1. `FiveM.app\data\` — real layout and sizes (SYSTEM.md 2.4 ⚑)

| Folder | Files | Size | Zero-byte files | Last write | What it is |
|---|---:|---:|---:|---|---|
| `cache` | 29 | 166 MB | 1 | 2026-12-15 | launcher working cache (see 1.1) |
| `server-cache` | 4 | 0 MB | 2 | 2026-07-28 | `db\` (LevelDB index) + empty `unconfirmed\` |
| `server-cache-cl2` | 4 | 0 MB | 2 | 2026-11-29 | same, second client |
| `server-cache-priv` | 9 580 | **19.1 GB** | 0 | 2026-12-02 | streamed server assets (`cache_<40 hex>`), `db\`, `unconfirmed\` |
| `server-cache-priv-cl2` | 133 | 132 MB | 0 | 2026-12-01 | same, second client |
| `nui-storage` | 6 033 | 1.8 GB | 290 | 2026-12-15 | Chromium (CEF) profile of the in-game UI |
| `nui-storage-cl2` | 1 345 | 274 MB | 166 | 2026-12-01 | same, second client |
| `game-storage` | 98 | **5.7 GB** | 1 | 2026-12-15 | game data per build + Rockstar launcher/profiles — **never touched** |

No `cache\game`, `cache\browser` or `server-cache\game` folder exists: the hosting-provider guides found
online (Shockbyte, ZAP) describe an older layout where game data lived in `cache\game`. On this FiveM
(release 1268100116) game data lives in **`game-storage`**, which confirms the spec's "never touch".

### 1.1 `data\cache`
`subprocess\` (the per-build `FiveM_b<build>_GTAProcess.exe`, `FiveM_ChromeBrowser`, `FiveM_DumpServer`,
`FiveM_ROS*` images + `debug.log` — mtimes equal the last FiveM update / launch, i.e. FiveM writes them
itself), `executable_snapshot_<hash>.bin` (3 files, ~47–56 MB each, one per GTA executable seen),
`hints_<hash>.dat`, `servers\` (server info JSON + icons), `crashometry` (rewritten every launch — read
by the crash section), and **`launcher_skip_mtl2`** (0 bytes, a marker file).
- Decision: the light clean deletes everything in `cache` **except `launcher_skip_mtl2`** (a zero-byte
  preference marker; deleting it gains nothing and may re-ask a launcher question). Keep-list is in code
  (`cache::KEEP_IN_CACHE`) and tested.

### 1.2 `server-cache*` / `server-cache-priv*`
- `db\` is a **LevelDB** index (`CURRENT`, `MANIFEST-*`, `*.log`, `*.ldb`, `LOCK`).
  - Public `server-cache\db\CURRENT` = text `MANIFEST-000600\n` (16 bytes), and that manifest exists.
  - **`server-cache-priv\db\CURRENT` is 36 bytes of binary** and `LOCK` is 20 bytes: the private cache's
    index is **encrypted**. Its content cannot be validated; only "CURRENT missing/empty" and
    "no MANIFEST-* at all" can be detected.
- `cache_<sha1>` files: the name is **not** the SHA-1 of the content (5/5 sampled files differ) — the
  files are encrypted/keyed, so per-file content verification is impossible.
- `unconfirmed\` holds partial downloads (`cache_<8 hex>`, some exactly 20 bytes = header only). In
  `server-cache-priv` there are 20 of them (32.5 MB) dating from 2026-09: FiveM does not clean them up.

### 1.3 `nui-storage*`
A full CEF profile: `Default\` (Local Storage, IndexedDB, cookies of the in-game UI), `Cache`,
`GrShaderCache`, `context-server_<id>\` (one per server: 27 MB–400 MB), Chromium component caches.
- **Zero-byte files are normal here** (290 files: LevelDB `LOCK`/`.log`, Chromium markers).
- Deleting it (full clean) also deletes what servers' UIs saved in **Local Storage** (HUD positions,
  phone settings…). The fix plan says so before the user confirms.

### 1.4 `game-storage` (never touched)
`update+update.rpf_<sha1>` / `update+update2.rpf_<sha1>` / `override+update+update.rpf_<sha1>` (0.4–2 GB
each), `GTA5.exe_<sha1>` (one per build), `game_files.dat`, **`ros_*` (Rockstar launcher data and
documents, i.e. the Rockstar sign-in state)**, `game_profiles\`, `launcher\`. Deleting it means GBs of
downloads and a new Rockstar sign-in. The cleaner works from an allow-list of folder names, refuses any
path under `game-storage`, and never follows junctions/symlinks (a link inside a cache folder is removed
as a link; its target is untouched — tested with a real junction pointing at a mirror `game-storage`).

## 2. What FiveM rebuilds on its own
| Item | Rebuilt by FiveM? | Evidence |
|---|---|---|
| `cache\subprocess\*` | yes, at launch | mtimes = update/launch times; core findings §3 |
| `cache\crashometry`, `cache\servers\*` | yes, every launch / server list refresh | mtimes = last launch |
| `cache\executable_snapshot_*`, `hints_*` | yes (snapshot per executable hash) | names keyed by hash, several generations present |
| `server-cache*\db` + `cache_*` | yes: assets are re-downloaded from the server on next join | it is a download cache; first join after a clean is slower |
| `nui-storage*` | yes (empty profile) — **but servers' saved UI data is lost** | CEF profile |
| `game-storage` | re-downloads GBs + Rockstar sign-in | never cleaned |

Rebuild after a clean was **not observed live** (FiveM was not started in this session); the table
combines file evidence with how FiveM uses these folders. The UI says "FiveM rebuilds it on next start
(first start is slower)" and nothing stronger.

**Cache levels on this machine:** light (`cache` + `server-cache` + `-cl2`) = **166 MB**; full adds
`server-cache-priv(-cl2)` + `nui-storage(-cl2)` = **+21.3 GB**. The light clean barely frees space here;
the size check therefore reports both levels and offers the full clean as the alternative when the
private cache is large.

## 3. "Cache corrupt" (SYSTEM.md 2.4 ⚑)
The spec's "zero-size files or broken index" needs narrowing:
- Zero-byte files are **normal** (LevelDB `LOCK`/`.log`, CEF markers, `launcher_skip_mtl2`) → not corruption.
- What *is* checked: (a) a plain LevelDB `db\CURRENT` that is missing/empty or names a `MANIFEST-*` that
  does not exist; (b) an encrypted (`-priv`) `db\` with no `CURRENT` or no `MANIFEST-*`; (c) zero-byte
  `cache_*` entries in `server-cache*` (an entry always has at least a header); (d) zero-byte executables
  in `cache\subprocess\`. (a)–(d) → error → full clean.
- Stale `unconfirmed\` partial downloads older than 7 days → info only (FiveM leaves them; a clean removes them).
- Real machine result: **no corruption** (indexes consistent, no zero-byte entries).

## 4. FiveM's own file manifest — better than our baseline for `fivem.integrity` (⚑)
`FiveM.app\content_index.xml` = `<Caches><Cache ID="fivereborn" Version="1268100116"><![CDATA[<CacheInfo>
<ContentFile Name=… Size=… SHA1Hash=… SHA256Hash=… CompressedSize=…/>…` — the manifest is **inside a
CDATA block**. 419 files (`citizen\` 231, `bin\` 84, top-level DLLs…).
- On this machine **all 419 files exist, sizes match, SHA-256 match** (full hash pass: 12 s in
  PowerShell; Rust `sha2` is faster). It is shipped by FiveM itself, so it is correct right after an
  update and does not depend on the user having created a Files baseline.
- `fivem.integrity`: quick scan = existence + size; full scan = SHA-256 of every file.
- Files not in the manifest: top-level `CitizenFX.ini`, `cef_console.txt`, `desktop.ini`,
  `FiveM.installroot`, `content_index.xml` itself, folders `data`, `logs`, `crashes`, `plugins`; and in
  `citizen\` exactly one extra file: `common\data\visualsettings.dat` (created by the Files section's
  "Create" flow on 2026-12-17 03:09). Extras are reported as info ("added by a mod or editor").
- **Fix:** restore the file from a 911 Launcher backup whose stored copy has the manifest's SHA-256
  (checked before writing). Deleting a damaged file "so FiveM re-downloads it" (spec ⚑) was **not
  adopted**: re-download could not be verified without running FiveM. When no good copy exists the fix
  says so honestly (guidance: "FiveM's updater repairs it on the next update; reinstall FiveM if it
  will not start").

## 5. System facts used by the checks (read-only)
| Check | Source | This machine |
|---|---|---|
| `sys.dotnet10` | `HKLM\SOFTWARE\WOW6432Node\dotnet\Setup\InstalledVersions\x64\InstallLocation` (→ `C:\Program Files\dotnet\`), then `%ProgramFiles%\dotnet`, `DOTNET_ROOT`; look for `shared\Microsoft.NETCore.App\10.*` | **10.0.10** present (+ 8.0.21). `gtaformats.csproj` targets `net10.0-windows` without WinForms/WPF → only `Microsoft.NETCore.App` is needed |
| `sys.vcredist` | `HKLM\SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64` (`Installed`, `Version`), WOW6432Node mirror | `Installed=1`, `v14.52.37025.00` |
| `sys.ram` / pagefile | `sysinfo` total RAM; `Win32_PageFileUsage` / `AutomaticManagedPagefile` | 16 GB RAM, page file **28 GB**, system-managed |
| `sys.disk` | `GetDiskFreeSpaceExW` on the FiveM.app drive | C: 119.5 GB free |
| `sys.gpu_driver` | `HKLM\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-…}\000N` (`DriverDesc`, `ProviderName`, `DriverVersion`, `DriverDate`) — readable unelevated (the `Properties` subkey is denied, not needed) | NVIDIA RTX 4060 Laptop `32.0.16.2147` dated 2026-11-28; Intel UHD `32.0.101.6790` dated 2025-04-28 (iGPU: not judged when a discrete GPU exists) |
| `gta.path` candidates | `HKLM\SOFTWARE\WOW6432Node\Rockstar Games\Grand Theft Auto V` `InstallFolder` | `…\Grand Theft Auto V Legacy` (= `IVPath`) |

The page-file size needs WMI. To keep the quick scan under 1 s without a WMI client dependency,
`sys.ram` reads the page-file size from `GlobalMemoryStatusEx` (`ullTotalPageFile − ullTotalPhys` =
committed page-file capacity) — on this machine 28 GB, matching WMI (verified by the probe example:
28 672 MB).

### 5.1 Measured timings (release build, `cargo run --release -p l911-repair --example probe`, read-only)
| Step | Time | Note |
|---|---|---|
| Quick-scan cache size (light folders, 29 files) | 50–200 ms | |
| Full-scan cache size (all folders, ~17 k files, 21.5 GB) | **2.8 s** | first version used `symlink_metadata` per file: 17–21 s. Now uses the directory-listing metadata (`DirEntry::metadata`, no file open) |
| `fivem.integrity` quick (size of 419 files) | 0.25–0.8 s | |
| `fivem.integrity` deep (SHA-256 of 419 files, ~760 MB) | 3 s warm, **29–70 s cold** | cold = first read after boot / under real-time antivirus. Full-scan timeout for this check and `cache.size` is 300 s; other checks 60 s; net checks 4–10 s |
| Process list for `sys.conflicting_software` | ~100 ms, 602 processes | core's `SysinfoSource` only returns `fivem*` processes, so repair lists processes itself (`sysinfo`, names only) |

So the quick scan (no hashing, light cache only, no network) stays well under 1 s, and the full scan
is "up to about a minute the first time". The UI says so on the Full scan button.

### 5.2 Real app run (read-only, 2026-12-17)
The dev app ran with `LOCALAPPDATA` = a scratch folder holding a junction to the real `FiveM` folder, so the
launcher's own data stayed out of the real profile. No fix button was pressed.
- **Start-up quick scan:** 795 ms (logged with the other plugins starting), 0 errors, 0 warnings.
- **Full scan from the UI:** 22.7 s the first time, 14.6 s warm, 46.3 s while other builds were loading the PC. 17 passed and 3 notes:
  - 20 unfinished downloads (32 MB);
  - FiveM files OK, plus 1 file added by the Files section (`visualsettings.dat`);
  - server connection: "join a server first" (no server joined in that session).
- Results: `docs/screens/repair/real-scan.txt`; screens 20–22.
- **Change made after the run:** the unfinished-downloads note recommended a Deep clean, which would delete
  21 GB to free 32 MB. It is now information only, with no fix.

## 6. Spec notes (filed in `docs/requests/repair.md`)
1. Cache levels: say that `server-cache-priv` is where the size is (19 GB here) and that full clean also
   wipes servers' saved NUI Local Storage.
2. `cache.corrupt`: replace "zero-size files" with the rules in §3.
3. `fivem.integrity`: use `content_index.xml` (FiveM's manifest), not the Files baseline.
4. Preflight step 6 (auto light clean): cache is not backed up, so an automatic delete conflicts with
   "irreversible only after a clear confirm". Implemented as **opt-in** (`RepairSettings.preflight_auto_clean`,
   default off: the step only warns when the cache is over the limit).
