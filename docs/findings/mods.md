# Findings — mods session (wave 3)

Inspected **read-only** on the user's machine, 2026-12-17. Nothing under `%LOCALAPPDATA%\FiveM`,
`%APPDATA%\CitizenFX` or the GTA install was written, moved or deleted. FiveM was not running and was
not started. Game archives were only opened for reading through `gtaformats` (keys cache and every
extracted file in a temp folder outside the repo; Rockstar files are **not** committed).
All tests run on temp folders that mirror the layout (`FiveM\FiveM.app\{mods,citizen,plugins}`, a fake
GTA folder with `GTA5.exe` + `x64a.rpf` + `update\update.rpf`).

## 1. Real state of the folders (⚑ SYSTEM.md 2.3)

| Path | State on this machine |
|---|---|
| `FiveM.app\mods\` | **does not exist** (no mods installed). The mods section creates it on the first RPF install; removing the last managed archive removes the files it created (the folder itself is left, empty). |
| `FiveM.app\plugins\` | exists, **empty** |
| `FiveM.app\citizen\common\data\` | `gameconfig.xml`, `gta5_cache_y.dat`, `ui\pausemenu.xml` (shipped by FiveM) **+ `visualsettings.dat`** created by the files section's "Create" flow on 2026-12-17 03:09 (backed up as "absent"). |
| `FiveM.app\citizen\platform\` | FiveM's own overrides of `platform:/`: `audio\config\categories.dat22.rel`, `data\control\{default,settings}.meta`, keyboard layouts. Per-build folders `citizen\platform-<build>\` exist for every supported build. |
| `CitizenFX.ini` | `PureLevel=0` (client side), `DefaultBuild=3258`, `SavedBuildNumber=3889`, `UpdateChannel=beta`, `IVPath` = GTA V Legacy. |
| GTA folder | clean: no `mods\`, no `.asi`, no `dinput8.dll`/`dxgi.dll`/`d3d11.dll`, no OpenIV files. |

## 2. How FiveM loads `mods\`, `plugins\` and `citizen\` (evidence)

Evidence comes from strings inside the installed FiveM binaries (read with `grep -a`, no execution) and
from FiveM's own shipped files. **Nothing was verified in-game** (that needs FiveM started; wave 4).

- **`mods\`** — `citizen-mod-loader-five.dll` contains `cfx:/mods/`, `RPF_FILE`, `common.rpf`,
  `update\update.rpf`, `platform:/`. FiveM mounts **RPF archives** from `FiveM.app\mods\` and matches
  them to the game's archives **by relative path** (`mods\update\update.rpf` replaces
  `<GTA>\update\update.rpf`, `mods\x64e.rpf` replaces `<GTA>\x64e.rpf`, DLC packs keep their path,
  e.g. `mods\update\x64\dlcpacks\<pack>\dlc.rpf`). Loose files in `mods\` are not loaded by this
  loader (no loose-file code path in the strings) → the launcher **only writes `.rpf` files** into
  `mods\` and turns loose assets into entries inside a mods\ copy of their archive.
- **`plugins\`** — `rage-graphics-five.dll`: `Loaded graphics mod: %s`, `Ignored graphics mod: %s -
  these should go in plugins/ now!`; `asi-five.dll` refuses `OpenIV.asi`; `legitimacy.dll` refuses
  .NET plugins. `.asi`/`.dll` plugins load from `plugins\` and servers can refuse them. The launcher
  never installs graphics DLL packs (user rule); `PluginDetector` warns and needs explicit consent for
  any `.asi`/`.dll`, and they count as `plugin` (blocked by pureLevel ≥ 1).
- **`citizen\`** — FiveM itself ships game-file overrides in `citizen\common\data\` (`gameconfig.xml`
  is also `update.rpf/common/data/gameconfig.xml`) and `citizen\platform\data\control\*.meta`
  (= `platform:/data/control/`). So `citizen\common\` is an overlay of `common:/` and
  `citizen\platform\` of `platform:/`. The launcher writes **native data** overrides there
  (`visualsettings.dat`, `timecycle\w_*.xml`, `levels\gta5\weather.xml`, `ai\weapons.meta`).
  Whether the overlay wins over the `update.rpf` copy for each of these files is **unverified in-game**;
  if one does not, the same edit can target `mods\update\update.rpf` (setting `graphics_target`,
  see §6) at the cost of a 1.9 GB copy.
- FiveM's updater restores `citizen\` on every update (SYSTEM.md 1.8) → on `FiveMUpdated` the mods
  section re-applies every `citizen\` target of enabled mods and notifies.

## 3. What each pureLevel blocks (⚑ 2.3.5)

- `net.dll` contains `sv_pureLevel`; `glue.dll` `pureLevel`/`currentPureLevel`; `nui-core.dll`
  `nuiTargetGamePureLevel`; `rage-device-five.dll`: "The server you are trying to join has enabled
  'pure mode', but you have modified game files…". The client learns the level from the server and
  checks the files itself.
- FiveM server docs (`docs.fivem.net/docs/server-manual/server-commands/`, read through a summary,
  not verbatim): **1 = blocks all modified client files except audio files and known graphics mods;
  2 = blocks all modified client files.** Level 0 = no check. The docs name only audio and graphics;
  textures, models and gameplay meta (`weapons.meta`) are not named → treated as blocked at 1.
- "Known graphics mods" is FiveM's own allow-list (not public). The launcher's `graphics` category
  (visualsettings, timecycle, weather, lens/sky textures) is **likely** allowed at 1; it is flagged
  `confidence: "likely"` in `rules/pure_level.json` so the UI says "probably allowed".

Resulting rules (`rules/pure_level.json`, editable without a rebuild):

| Category | 0 | 1 | 2 | Examples |
|---|---|---|---|---|
| `audio` | ✓ | ✓ | ✗ | `.awc`, `.rel`, `audio/` |
| `graphics` | ✓ | ✓ (likely) | ✗ | visualsettings, timecycle, weather, `.ytd` under `textures/`, `graphics` presets |
| `models` | ✓ | ✗ | ✗ | `.ydr/.yft/.ytd` of vehicles, peds, weapons |
| `gameplay_data` | ✓ | ✗ | ✗ | `weapons.meta`, handling, `.ymt`, `.meta` |
| `scripts` | ✓ | ✗ | ✗ | `.lua`, `.ysc` (FiveM resources are server-side; a client pack with scripts is refused at install) |
| `plugin` | ✓ | ✗ | ✗ | `.asi`, `.dll` |

Audio at level 2 follows the docs (blocked). PLAY never bypasses the check: blocked mods are moved
aside for the session (journal + backup) and come back after `GameExited`.

## 4. Real file shapes the editors use (GTA V Legacy 1.0.3889 `update.rpf`)

- `common/data/ai/weapons.meta` (1.1 MB, CRLF, ASCII): `CWeaponInfoBlob` → `Infos/Item/Infos/Item
  type="CWeaponInfo"` ×91 (+ DLC weapons in `dlc_patch/*/common/data/ai/weapon*.meta`). Each has
  `Name`, `Model`, `Audio` (empty for melee), `Group`, `DamageType` and numeric `value="…"` stats
  (`Damage`, `ClipSize`, `AccuracySpread`, `TimeBetweenShots`, `Range`… ). `schemas/weapons.json` lists the
  editable stats with safe ranges.
- `common/data/timecycle/w_<weather>.xml` (×17 incl. `_halloween`/`xmas`): `<timecycle_keyframe_data>`
  → `<cycle name=…>` → `<region name="GLOBAL|URBAN">` → **380 parameters**, each a line of **13
  floats** (time keyframes, not 24 hours). Which hour each of the 13 columns is = **guess**
  (0,5,6,7,10,13,16,17,18,19,20,21,22 — community docs); the editor labels them from
  `schemas/timecycle.json` and never assumes 24.
- `common/data/levels/gta5/weather.xml`: `WeatherGpuFx` (particles) + `WeatherTypes` ×17
  (`Sun`, `Cloud`, `WindMin/Max`, `Rain`, `Snow`, `Fog`, ripples, ocean waves, `TimeCycleFilename`,
  `CloudSettingsName`). Numeric `value="…"` attributes are what the graphics editor changes.
- `visualsettings.dat`: see `docs/findings/files.md` §2 (1,118 keys, schema owned by files).

## 5. OIV packages

- No `.oiv` on this machine; tests build their own package (zip with `assembly.xml` v2.2 + `content/`)
  and the conversion runs against a fake GTA folder with a **real RPF built by `gtaformats rpf.create`**
  when the sidecar exe is present (skipped with a message otherwise).
- Conversion rule (SYSTEM.md 2.3): `<archive path="update/update.rpf">` → the original
  `<GTA>\update\update.rpf` is **copied** to `FiveM.app\mods\update\update.rpf` (only if not already
  there) and `<add>`/`<delete>`/`<xml>` are applied to the copy. The GTA folder is never written (the
  sidecar refuses any write inside it too). Loose `<add>` targets in the GTA root (`.asi`, `.dll`) are
  plugins → warning + consent, written to `plugins\` only.
- `<xml>` edits use OpenIV's operations (`add` with `append="First|Last"`, `replace`, `remove`) on an
  XPath subset (absolute/relative steps, `*`, `[n]`, `[@a='v']`, `[Child='v']`). An unsupported path
  fails the **plan** step (nothing is written).

## 6. Design decisions this leads to

- **Every mod becomes targets:** `file` (a whole file in `FiveM.app`), `rpf_entry` (an entry inside a
  `mods\` archive), `xml_value` (one value in a native data file). The state on disk is always
  *recomputed* from the base content + the enabled mods in load order, so toggle, uninstall, load
  order, profiles and pureLevel-session disabling are the same operation and never drift.
- Graphics presets and weapon edits are stored as mods of kind `graphics` / `weapons` (same
  backups, journal, conflicts and profiles). Presets are built **only from native data values** —
  no ReShade, ENB or graphics DLL is installed, suggested or downloaded.
- Weapon **stat** edits are locked: allowed only when the selected server is in "My private servers"
  (mods settings) or for local play, and they are `gameplay_data` (pureLevel 0 only).
- Disk cost: a mod that edits `update.rpf` makes a 1.9 GB copy in `mods\` (FiveM requires the whole
  archive). The install backup of a managed archive that already existed is that size too
  (content-addressed, so identical copies are stored once).
