# Findings — perf session (wave 2)

Inspected **read-only** on the user's machine, 2026-12-17 (Windows 11 Home 26300, non-elevated
shell). Nothing in the registry, power settings, NVIDIA driver profiles, `%APPDATA%\CitizenFX` or
`FiveM.app` was written. FiveM / GTA were **not running** during the inspection.

## 1. GPU and driver
| Item | Value | Source |
|---|---|---|
| dGPU | NVIDIA GeForce RTX 4060 Laptop GPU, 8188 MiB, VBIOS 95.07.52.00.47, PCI 01:00.0 | `nvidia-smi` |
| Driver | **621.47** (WDDM `32.0.16.2147`) | `nvidia-smi`, `Win32_VideoController` |
| iGPU | Intel UHD Graphics, driver 32.0.101.6790 | `Win32_VideoController` |
| NVML | `C:\Windows\System32\nvml.dll` present → `nvml-wrapper` loads it at runtime, unelevated | file check |
| NvAPI | `C:\Windows\System32\nvapi64.dll` present | file check |
| Idle readings | 62 °C, 752 MiB used, 11 W, 855 MHz core / 810 MHz mem, P5; `power.limit` = N/A (laptop) | `nvidia-smi` |

- **Hybrid (Optimus) laptop**: the game renders on the RTX 4060, the desktop is composed on the
  Intel iGPU. PresentMon reports such frames as hybrid/composed flips; FPS and frame time are still
  correct (they come from the app's Present calls).
- NVML `power.limit` is not exposed on this laptop → the UI shows power draw only, no limit.
- CPU: i7-13620H; RAM 16 GB (16 786 096 128 bytes).

## 2. Power plan (`win.power_plan`)
- `powercfg /list` shows only **Balanced** (`381b4222-…`, active) and an OEM **Silent** plan.
- Sleep: **Modern Standby (S0 Low Power Idle)** only. On S0 systems Windows hides the classic plans:
  *High performance* (`8c5e7fda-…`) and *Ultimate* (`e9a42b02-…`) are queryable with
  `powercfg /query` but not listed.
- Power **mode overlay** is already **Best performance**:
  `HKLM\SYSTEM\CurrentControlSet\Control\Power\User\PowerSchemes`
  `ActiveOverlayAcPowerScheme = ActiveOverlayDcPowerScheme = ded574b5-45a0-4f42-8737-46345c09c238`.
- Decision: `win.power_plan` treats **Balanced + Best-performance overlay** as "already at maximum"
  (`is_applied = true`, apply is a no-op with that reason). Otherwise it activates the first
  available of Ultimate → High performance through the helper and journals the previous scheme.
  It never creates or duplicates schemes (`powercfg -duplicatescheme` would be a persistent change).
- **Spec note:** on Modern Standby laptops Microsoft recommends Balanced + power mode; switching to a
  hidden classic plan can disable the vendor's tuning. SYSTEM.md 2.6 should say so (request filed).

## 3. Game Mode / HAGS
| Setting | Location | Value |
|---|---|---|
| Game Mode | `HKCU\Software\Microsoft\GameBar\AutoGameModeEnabled` | **1** (on); `AllowAutoGameMode` = 1 |
| HAGS | `HKLM\SYSTEM\CurrentControlSet\Control\GraphicsDrivers\HwSchMode` | **2** (on) |

- `win.game_mode`: already applied on this machine; apply/revert work on the HKCU value and restore
  the exact previous state (value or *absent*).
- `win.hags`: notice only (needs admin + reboot). Shown as "On" here.

## 4. Game settings files
- FiveM reads **`%APPDATA%\CitizenFX\gta5_settings.xml`** (2437 bytes, `version 27`,
  `configSource SMC_AUTO`). GTA's own `Documents\Rockstar Games\GTA V\settings.xml` exists too
  (2436 bytes) but FiveM does not use it → `game.preset_*` / `game.vram_guard` write only the
  CitizenFX file.
- Current values (subset): `TextureQuality 0` (normal), `ShaderQuality 0`, `ShadowQuality 1`,
  `ReflectionQuality 0`, `MSAA 0`, `FXAA on`, `PostFX 0`, `LodScale 0.8`, `Tessellation 1`,
  `DX_Version 2` (DX11), `1920×1080 @ 144`, **`Windowed 2` = borderless** (the overlay works in this
  mode), `VSync 0`.
- Value encoding: `<Key value="…"/>` under `<graphics>` / `<video>`; quality enums are 0 = Normal,
  1 = High, 2 = Very High, 3 = Ultra (shadow/reflection/grass/particle/water/shader/texture
  follow the in-game list; Texture has no Ultra → max 2).
- **`visualsettings.dat`**: no override exists under `FiveM.app\citizen\common\data\` (only
  `gameconfig.xml`, `gta5_cache_y.dat`, `ui\`). The vanilla file lives inside `update.rpf`.
  → `data.light_effects` is reported **unavailable** until an override file exists (needs the files
  section's RPF extract to create one from the vanilla copy). Tested on a fixture.

## 5. Game processes (from `docs/findings/core.md`)
`FiveM_b<build>_GTAProcess.exe`, `FiveM_cl2_b<build>_GTAProcess.exe`, `FiveM_GTAProcess.exe`
(no build flag). The helper accepts exactly these names for PresentMon
(`^FiveM_(cl2_)?(b\d+_)?GTAProcess\.exe$`, case-insensitive) plus `GTA5.exe`.

## 6. PresentMon (⚑)
- Pinned: **PresentMon 2.6.1** (`PresentMon-2.6.1-x64.exe`, 980 320 bytes, SHA-256
  `809c339627136cb618b1c702a330045614d90bed42a9a4c74f0d817d8142845a`), Intel's GitHub release,
  Authenticode signature *Intel Corporation* (valid). MIT licence. See `sidecars/presentmon/README.md`.
- Live capture needs elevation (ETW) **or** membership in *Performance Log Users*; the user is in
  neither → it runs inside `l911-helper` (UAC).
- Default CSV columns of 2.6.1 (verified by running the pinned binary on Intel's own test trace
  `Tests/Gold/test_case_5.etl` with `--etl_file`, which needs no elevation):
  `Application,ProcessID,SwapChainAddress,PresentRuntime,SyncInterval,PresentFlags,AllowsTearing,
  PresentMode,TimeInMs,MsBetweenSimulationStart,MsBetweenPresents,MsBetweenDisplayChange,…`
  — a UTF-8 BOM precedes the header, missing values are `NA`. `--v2_metrics` renames them
  (`CPUStartTime,FrameTime,…`) and `--v1_metrics` uses `TimeInSeconds,msBetweenPresents,…`.
  The parser maps all three by header name; fixtures for each are in `crates/l911-perf/tests/data/`.
- **Not verified live** (needs a UAC click and a running game): the elevated capture of a real
  `FiveM_*_GTAProcess.exe`. Everything up to the helper boundary is tested; see the report.

## 7. NVIDIA driver profile (`nv.profile`, ⚑)
- Not inspected: reading DRS needs NvAPI through undocumented-by-header function IDs; writing it
  needs admin. Shipped **disabled** — see the reason in `crates/l911-helper/src/nvidia.rs` and the
  report.

## 8. Restored state (re-read 2026-12-17 after all tests and the app run)
Nothing on the machine was left changed. Re-read after `cargo test`, the real-app run and the
overlay screenshots:

| Setting | Before | After |
|---|---|---|
| Active power scheme | Balanced `381b4222…` | Balanced `381b4222…` |
| Power-mode overlay AC/DC | Best performance `ded574b5…` | same |
| `HKCU\Software\Microsoft\GameBar` AutoGameModeEnabled / AllowAutoGameMode | 1 / 1 | 1 / 1 |
| HAGS `HwSchMode` | 2 | 2 |
| `%APPDATA%\CitizenFX\gta5_settings.xml` SHA-256 | `fb90940600c4df0e…` | `fb90940600c4df0e…` |
| `citizen\common\data\visualsettings.dat` override | absent | absent |
| Test key `HKCU\Software\911LauncherTest` | — | removed (created/deleted by the registry round-trip test) |
| PresentMon process / `L911PresentMon` ETW session | none | none |

Tweak tests ran on fakes (power, HKCU, processes, helper) and on temp copies of the settings files;
the only real-system test writes were the throw-away HKCU test key above. The real app was run
unelevated with monitoring on (sensors only — FiveM was not running, so no UAC / PresentMon); no
tweak was toggled. The overlay was shown and hidden with the hotkey over an Explorer window that was
opened for the screenshot and closed again. One side effect: an already open Notepad window of the
user was moved to the top-left corner (0,0, 1100×640) during a first overlay attempt; a tab opened
for it (`docs/findings/perf.md`) was closed again.
