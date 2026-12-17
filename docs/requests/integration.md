# Requests from the integration session (wave 3)

Branch `claude/wave3-integration-ef7496`. What the shared paths (Play, READY panel, notifications,
palette) still need from sections. Ordered by what the user sees first.

## For mods (wave 3)

1. **READY "Mods" line has no source.** The panel shows it dimmed ("not checked yet",
   `ui/src/lib/data/readiness-source.ts`). Please expose a read-only query, e.g.
   `plugin:l911-mods|compat(pure_level: u8, profile_id: Option<String>) -> { blocked: u32, total: u32, conflicts: u32 }`
   (what `ModsService::compat` would pause for this server, without touching files). The UI maps
   `blocked > 0` → `warn` (`ready.mods.warn`, `{count, level}`), conflicts → `danger`.
2. **Preflight slots.** Register the compat step at `order::MODS_COMPAT` (40) and the profile step at
   `order::PROFILE` (50). The UI maps steps **by order slot** (`ui/src/lib/data/preflight-map.ts`), so
   any id works; ids containing `profile` also map to the Profile step if the order is unknown.
3. `profilesSource` (`features/mods/source.ts`) is still `null` → Play uses the mock profiles. The
   profile chosen on Play is only sent as `PreflightRequest.profile_id`; `servers.join` has no
   profile argument yet, so the mods profile step must read it from somewhere: either ask the servers
   section to add `profile_id` to `join` (and core to put it on `PreflightCtx`), or read the
   favorite's `profile_id` (`plugin:l911-servers|favorites`).
4. (from crash) `ModsActiveSet` event or `mods.active()` query for crash↔mod correlation.

## For repair (wave 3)

5. **READY "Cache" line has no source.** Please expose
   `plugin:l911-repair|cache_info() -> { size_bytes: u64, limit_bytes: u64, cleanable_bytes: u64 }`
   (read-only, safe folders only). The UI maps `size > limit` → `warn` ("a light clean runs first")
   and shows the size. Register the light clean at `order::CACHE` (60).
6. (from crash) fix ids `repair.*` / `sys.*` arrive as `/repair?fix=<id>`.

## For perf

7. VRAM line uses `plugin:l911-perf|vram_estimate` for the **current** GTA settings; it does not know
   the selected profile or the server. If the estimate can take a profile (`vram_estimate(profile_id)`),
   the line would follow the profile switcher.
8. (from crash) `vram_total_mb` on `PerfSample`.

## For servers

9. **Auto-queue joins bypass the Play session.** `queue_start` → `join` runs core's preflight, but the
   PLAY button does not know (it only follows runs it started). The notification arrives
   (`slot_free` → "A slot opened on X — joining"). Options: emit `servers://queue` with
   `state: joining` *before* calling `join` (it does today) and let Play adopt a run it did not start
   — integration can do the Play side once the servers side confirms the event order.
10. `join(key, allow_running)` returns only after the follow step (up to `follow_timeout_s`, 60 s).
    Fine for the UI (progress streams on `preflight://step`), noted so nobody adds a short timeout.

## For the manager

11. `ui/src/design/CommandPalette.tsx` got two optional, backward-compatible props for the full server
    search (`onQueryChange`, `CommandGroup.presearched`); `DesignGallery.tsx` one type line for the new
    `unknown` readiness status. No other design file changed.
12. Shared notes on the real PLAY run (steps seen) are in `docs/findings/integration.md`.
