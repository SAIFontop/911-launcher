# Requests from the mods section (wave 3)

Things outside `crates/l911-mods/`, `ui/src/features/mods/`, `rules/{mods_*,pure_level}.json` and
`schemas/{weapons,timecycle,weather}.json` that the mods section needs. Most important first.

## For core

1. **`CoreEvent::ModsActiveSet { mod_ids: Vec<String>, at: i64 }`** (crash request §7). The mods
   crate already has the data: the `plugin:l911-mods|active` query returns `ActiveSet{mod_ids, at}`,
   and the Tauri event `mods://active-set` fires on start and after each install, toggle, uninstall,
   profile switch and PLAY session change. The crash crate cannot see Tauri events, so please add the
   variant. The mods crate will then publish it from the same place, which is a one-line change in
   `ModsService::emit_active`.
2. **`profile_id` on `PreflightCtx`.** `ProfileStep` (order `PROFILE` = 50) reads
   `ctx.get("profile_id")` first. If that is missing, it uses the profile bound to the server
   (`profile_bind`). Please put `PreflightRequest.profile_id` into the context under that key.
3. **PLAY profile activation is persistent, not session-scoped.** A profile switch during PLAY works
   like a normal mods transaction: it is backed up, journaled and can be undone, but it stays after
   the game exits. That matches "the profile is what you play with". If core wants session-only
   profiles, the step can write through `temp_change_files` like `CompatStep` does. This is a
   product decision.
4. **Known limit (correctness is fine):** after core's session revert puts back the files that
   `CompatStep` paused, the engine's "last written hash" for those targets is stale until the next
   mods operation. Merge stays correct because the engine recomputes from base + enabled mods.
   Only the "changed outside the launcher" warning can fire once by mistake. A
   `CoreEvent::SessionReverted { scope }` would let the mods crate refresh straight away. Today it
   uses `GameExited` → `session_restored`.

## For integration / Play page

5. **READY "Mods" line:** `plugin:l911-mods|compat(pure_level, server_key)` is read-only and returns
   `{pure_level, allowed[], blocked[], conflicts}`, where `conflicts` counts real overlaps (identical
   files are not counted). Map `blocked.length > 0` → `warn` and `conflicts > 0` → `danger`. Note
   that the second argument is the **server key**, not the profile id: weapons edits are blocked on
   any server outside "My private servers".
6. **Preflight slots:** the steps are registered at `order::MODS_COMPAT` (id `mods.compat`) and
   `order::PROFILE` (id `mods.profile`), as asked.
7. **`profilesSource`** in `ui/src/features/mods/source.ts` is now filled in: built-ins plus user
   profiles from `plugin:l911-mods|profiles`, and the mock in the browser. When the user picks a
   profile for a server on Play, please also call `plugin:l911-mods|profile_bind(server_key, profile_id)`.
   The profile step can then find it even if `profile_id` is not passed through (see 2).

## For repair (contract agreed with the repair session)

- **`plugin:l911-mods|health`** (read-only) returns
  `{ broken: { mod_id, name, reason, target }[], unresolved_conflicts }`:
  - `reason` is one of:
    - `missing`: the file or `mods\` archive is gone;
    - `changed`: the content or value is different from what the launcher wrote;
    - `payload_missing`: the mod's stored copy is gone.
  - Archive entries are checked at archive level only (the `mods\` copy exists), not entry by entry.
  - `unresolved_conflicts` counts overlaps with different content and no user pick.
- **`ModChanged { mod_id: "*" }`** is handled as "re-sync from disk":
  - **`Uninstalled`** (full reset):
    - Every enabled mod with a target in `FiveM.app` is marked off, with no writes there.
    - The `FiveM.app` bases are forgotten, so the clean files become the new base.
    - Parts of those mods in `CitizenFX` go back to base through a backed-up transaction.
      The reset does not touch CitizenFX, so without this a half-removed mod would stay there.
    - Mods that only touch `CitizenFX` stay on.
    - The state from before is saved under the reset's `backup_id`.
  - **`Restored`** (undo of the reset) with the same `backup_id`: the saved state comes back as
    it was. Repair must put the files back **before** it publishes.
  - Both cases are covered by the `repair_reset_and_undo_resync_the_registry` test.
  - Mods installed between the reset and its undo show up in `health` as broken, because the undo
    overwrote their files.

## For the UI shell / i18n

8. The mods strings live in `ui/src/features/mods/i18n/{en,ar}.json` (namespace `mods`). They have
   their own parity test and a backend-coverage test in `mods.test.ts`. Built-in profile names are
   under `mods:profiles.names.*` (`performance`, `balanced`, `cinematic`, `auto`). If Play shows
   profile names from the global namespace, please add `profiles.builtin.auto` there too.
9. **Browse button.** The drop zone accepts Tauri drag-and-drop and a pasted path. A "Browse…" picker
   needs `@tauri-apps/plugin-dialog` (JS + Rust + capability). The workspace does not have it, so
   that is for the manager to add.
10. The 3D weapon preview uses raw WebGL (`GlbView.tsx`), so no new dependency is needed.
    react-three-fiber would be optional later.

## For the manager

11. **`Cargo.lock` changed.** `l911-mods` adds `rusqlite 0.37` (bundled), `zip 2.4` (deflate),
    `blake3`, `quick-xml 0.42`, `uuid` (v4) and `base64 0.23`, and depends on `l911-files` by path
    (to share the gtaformats sidecar and the visual editors). Please move the ones the integration
    branch already shares to `workspace = true` when merging.
12. **Sidecar in worktrees.** OIV conversion uses `sidecars/gtaformats/dist/gtaformats.exe`, which is
    git-ignored, so fresh worktrees do not have it. The `sidecar_oiv` test prints SKIPPED unless
    `L911_GTAFORMATS` points at the exe. It was run and passed against the main checkout's build.
13. **In-game verification is still open.** The overlays are written to
    `FiveM.app\citizen\common\data\…` (`visualsettings.dat`, `levels/gta5/weather.xml`,
    `ai/weapons.meta`) and `FiveM.app\mods\*.rpf` copies (made by OIV conversion). The layout follows
    `docs/findings/mods.md`, but nobody has confirmed in a real game session that FiveM loads each
    overlay. Tests only run on temp mirrors, as the rules require. Please check once in the game,
    with backups, before release.
14. **SYSTEM.md §2.3 changes** (additive, see `docs/findings/mods.md`):
    - `mods.db` has tables `mods`, `mod_files`, `bases`, `archives`, `picks`, `profiles` and
      `profile_items`. Server ↔ profile bindings and private servers live in the `mods` settings
      section (core settings), not in the database.
    - Internal mods `edit-graphics`, `edit-weapons`, `preset-<id>` and `profile-overrides` hold editor
      changes, so every edit is a reversible mod.
