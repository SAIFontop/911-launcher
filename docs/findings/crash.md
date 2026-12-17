# Findings — crash session (wave 2)

Inspected **read-only** on the user's machine, 2026-12-17. Nothing under `%LOCALAPPDATA%\FiveM` was
written, moved or deleted; dumps were opened read-only or copied to a temp folder for tests. No dump,
`.gamelog`, log excerpt or Event Log text from this machine is committed; numbers below are
aggregates. FiveM was not running.

## 1. `FiveM.app\crashes\` (SYSTEM.md 2.5 ⚑)

| File | Seen | Content |
|---|---|---|
| `<uuid>.dmp` | 10 files, 3.9–16 MB, 2026-11-28 → 12-01 | Breakpad-written Windows x64 **minidump** (FiveM's `FiveM_DumpServer` subprocess). Streams: ThreadList, ModuleList (≈270 modules), MemoryList, Exception, SystemInfo, MiscInfo, HandleData, UnloadedModuleList, ThreadInfoList, **SystemMemoryInfo (21)**, **ProcessVmCounters (22)**, Token, plus Breakpad's `0x47670001` (dump/requesting thread ids) and `0x47670002` (assertion info). No MemoryInfoList, no FiveM-specific stream. |
| `<uuid>.dmp.gamelog` | 9 of 10 dumps (written 2–4 s after the dump) | **Not a log**: GTA's own "DEBUG INFO" text written by FiveM (`TryCollectCrashLog`). Sections: SYSTEM INFO (game state, **memory load %, physical/page-file total/free**), MISC INFO (**`Version : <build>.0-dev_ng_Live`**, player/camera position, health…), POOL INFO, ASSET STORES, **PACK INFO** (≈4 000 mounted RPFs, ends `Total : <used> / <limit>`), STREAMING INFO (`Is Out of memory : Yes/No`), NETWORK INFO, SCALEFORM, SCRIPT THREAD INFO. |
| `<uuid>-full.dmp` | none here | Optional full-memory twin (`CitizenFX.ini` `EnableFullMemoryDump`); ignored by the watcher. |
| `crashes\*.json` (spec guess) | **does not exist** | There is no per-crash JSON. |

- The dump without a `.gamelog` (`ac3c…`, 22 threads, 3.9 MB) was written **6 s after** another crash
  in the same session and faults on `0xDEED` inside `rage-graphics-five.dll`: a second process image
  captured while the game was already going down.
- FiveM keeps at most **10** dumps (`PruneCrashDumps` in `MiniDump.cpp`) and deletes the matching
  `.gamelog`/`-full.dmp`; the database keeps reports after FiveM prunes the dump (`dump_exists=false`).
- Real dump timestamps: the minidump header time equals the file mtime (± 2 s); the analyser uses the
  header time and falls back to the mtime.

### Privacy decisions taken from the real files
- `.gamelog` contains player/camera positions and network/session ids → only the fields listed in
  `src/gamelog.rs` are parsed (state, build, memory, packs, streaming OOM); nothing else is stored.
- Module paths contain the Windows user name → only the file name and a folder **kind**
  (`windows/fivem/gta/program_files/user_profile/other`) are stored or exported.
- `data\cache\crashometry` holds the **Rockstar account id** and the last server URL → only `gpu_name`
  and `gpu_id` are read (allow-list, tested).
- Log lines are redacted (`C:\Users\<name>\` → `C:\Users\<user>\`) before being stored or exported.

## 2. FiveM's own crash metadata

Source: citizenfx/fivem `code/client/launcher/MiniDump.cpp`, `CrashWordList.h`, `code/client/common/Error.cpp` (read online).

- **Crash signature** (shown in FiveM's dialog): `<module>+<RVA in uppercase hex>`; the game image is
  "unblamed" to `GTA5_b<build>.exe+…`, other modules keep their lower-cased name.
- **Three-word name** (`HashCrash`): `wordList[h & 0xFF]-wordList[h>>8 & 0xFF]-wordList[h>>16 & 0xFF]`
  over a 32-bit `HashString(signature)`, 256-word humanhash list. `HashString` is defined outside the
  files read; it is **assumed to be joaat (not lower-cased) — unverified**. Names are therefore labelled
  "computed" and only used as supporting evidence.
- `citizen\crash-data.json` (shipped, 2.1 KB here) maps three-word names → explanation written by the FiveM
  team; FiveM looks it up with `HashCrash(unblamed signature)`. None of this machine's 10 crashes has an
  entry under the computed names.
- `data\cache\crashometry`: binary records `u32 key_len, u32 value_len, key, value`; rewritten at every
  launch (keys here: `RockstarId`, `gpu_name`, `gpu_id`, `last_server_url`). Only valid for a crash in
  the launch that wrote it.
- `data\cache\error-pickup` (JSON, `message`, `file`, `line`, `sigHash`…): written when FiveM shows a fatal
  error. Not present on this machine now. Read when its mtime is within 10 min of the crash.
- `data\cache\session` (JSON, `status: crashed/exited/abnormal`) is described in the source but not present here.
- **`0xDEED`**: three dumps (in `citizen-devtools.dll`, `rage-graphics-five.dll`, `gta-streaming-five.dll`)
  are write access violations at exactly `0xDEED`. `Error.cpp` recognises "error exceptions" as access
  violations whose 2nd parameter equals `ERROR_CRASH_MAGIC` (value not found in the files read). Three
  different modules faulting on one fixed address is not an ordinary bug → KB rule `fivem-error-stop`
  (ceiling `likely`). The error text itself goes to the CitizenFX log (`Error: …`) and `error-pickup`.

## 3. Logs (`FiveM.app\logs\`)

- `CitizenFX_log_<YYYY-MM-DD>T<HHMMSS>.log`, one per launch. **The file name and `--- BEGIN LOGGING AT … ---`
  are UTC** (file `…T143228` has mtime 18:32 local, UTC+4). Lines start with `[ <ms> ]` = milliseconds since
  the launcher started (the BEGIN line carries its own stamp, e.g. 422).
- Only 6 logs exist (2026-12-12 → 12-15): FiveM rotates them, so **none of the 10 crashes (11-28 → 12-01)
  has a log** any more. Log tails will only exist for crashes caught live or soon after. The report says
  so instead of showing an empty box.

## 4. Windows Event Log (±2 min)

- Application **1000 is shared by many providers** (`Application Error`, `.NET Runtime`, `VMware NAT Service`,
  `vmauthd`…) → filtered by provider and kept only when the faulting app names FiveM/GTA.
- The game's own crash does **not** produce an `Application Error` 1000 (FiveM catches the exception and
  writes the dump itself). What does appear: `FiveM_DumpServer` faulting with `0xc0000409` about a minute
  after some crashes (2 of 10 within ±2 min). Shown as context, never as a cause.
- No `Display` 4101 (TDR) in the window around any crash on this machine. Read through
  `wevtutil qe … /f:xml` (language-independent `EventData`), no window shown (`CREATE_NO_WINDOW`).

## 5. What the real dumps say (aggregate)

| Signature (exception \| module \| offset/0x10 \| build) | Count | Analysis |
|---|---|---|
| `0xc0000005 \| fivem_b3889_gtaprocess.exe \| 0x93afd0 \| 3889` | 5 | write to `0x48` (null + 0x48), 71–388 s after launch. Same computed FiveM name each time. One has RAM 99 % / commit 96 % → `system-memory` (likely); the other four: unknown (raw evidence + "same signature ×5"). |
| `… \| libcef.dll \| 0xe0d00` | 1 | read `0x180`, commit 95 % → `system-memory` (likely) |
| `… \| gta-streaming-five.dll \| …` | 2 | one `0xDEED` (+ RAM 98 %) → `fivem-error-stop`; one write `0x1c` → unknown |
| `… \| citizen-devtools.dll`, `rage-graphics-five.dll` | 2 | `0xDEED` → `fivem-error-stop` (likely) |

- Memory at crash time was high in every dump: RAM load 82–99 %, commit 55–96 % of the limit (16 GB laptop).
- Module classification on real dumps: game image `FiveM_b3889_GTAProcess.exe` (in
  `FiveM.app\data\cache\subprocess\`), ≈95 FiveM DLLs, `bink2w64.dll` + `GFSDK_*` from the GTA folder,
  `MpOAV.dll` (Defender, trusted), `dinput8.dll` **from System32** (DirectInput — an ASI loader only when it
  sits next to `GTA5.exe`; first version flagged it, fixed with folder-kind conditions). FiveM ships its own
  `scripthookv.dll` inside `FiveM.app` → not flagged. No overlay hooks were loaded in these sessions.
- The stack walker (no symbols) produced a crashing-thread stack for 9 of 10 dumps; frames beyond the
  first come from stack scanning (`trust: scan`) and are hints, not a reliable call chain.

## 6. Spec deviations / additions

- Spec table columns kept as written; added `short_signature`, `server_name`, `report_json`,
  `analyzer_version` to `crashes`, and `sessions`, `session_mods`, `state` tables (pattern rates need
  sessions per factor; mods/profile state must survive restarts).
- KB entries carry their en/ar text inline (`text.en/ar.title/cause`) besides `cause_key`, so rules
  updated without an app release still display. Each entry has `evidence` (what it matches, why) and
  `sources`. Entry `confidence` is a **ceiling**.
- `CrashDetected` is published only for crashes caught live; the 90-day initial scan fills the timeline
  silently (otherwise every start would notify for old crashes).
