# Requests from the stats section (wave 3)

These are things outside `crates/l911-stats/` and `ui/src/features/stats/` that the stats section
needs, or touched. They are ordered by importance.

## For core (`l911-core`)

1. **There is no ping on the bus.** SYSTEM.md §2.7 asks for the average ping per session, taken
   "from `PerfSample`". But `PerfSample` has no ping field, and no other event carries one.
   - Today `play_sessions.avg_ping` exists and is always `NULL`. The UI hides it.
   - Proposal: add `ping_ms: Option<u32>` to `PerfSample`, filled by perf (or by servers, from the
     connected endpoint).
   - The recorder already keeps an `avg_ping` / `ping_n` accumulator. Wiring it in is one line in
     `recorder.rs` (`on_perf`).
2. **`GameStarted.at` must stay the process start time** when core re-announces a game that is
   already running after a launcher restart. The recovery logic relies on it, and on the same `pid`,
   to resume the open session instead of starting a new one. Please keep it that way, or tell stats
   if it changes.

## For the servers section

3. **A public history query for past connections.** Examples: `servers.connections(since, until)`,
   or a `recent` list with `connected_at` and `disconnected_at`.
   - Stats can only record sessions from the moment it is installed. With this query it could
     backfill play history from servers' own records, the same way it already imports crash history
     through `crash.list("all")`.
   - Stats will not read `servers.db` directly.

## For the design system (`ui/src/design`)

4. **`Chart` lacks three things stats needs:**
   - bars
   - point markers on bars (crash days)
   - categorical x labels (day and week buckets)

   So `ui/src/features/stats/StatsChart.tsx` is a feature-local uPlot wrapper that uses the same
   tokens: `--color-*`, `--font-mono`, `tnum` and the cursor colours. Please fold these into the
   design `Chart`, or approve the local wrapper.

## For the manager

5. **`Cargo.lock` changed**, but only in the `l911-stats` dependency list:
   - `chrono`, `rusqlite` (0.37, bundled; the same single `libsqlite3-sys` as crash and servers),
     `specta`, `specta-typescript`, `tauri-specta`
   - dev dependency: `tempfile`

   No new crate versions were added to the workspace.
6. **i18n is in its own namespace.** Strings ship in `ui/src/features/stats/i18n/{en,ar}.json`
   (namespace `stats`, with its own parity and plural test) and are added with
   `i18next.addResourceBundle`, the same way crash does it.
   - The page header uses the global `pages.stats.title` and `pages.stats.description`.
   - Merge the namespace into the global files later if you want one place.
7. **The Windows test manifest is per crate again.** `crates/l911-stats/build.rs` and
   `test-manifest.xml` were copied from crash, because test binaries that link tauri need
   Common-Controls v6. A workspace-level fix would remove these copies.
8. **SYSTEM.md §2.7: please reflect these extensions.** All are additive.
   - **`play_sessions` gained columns:** `game_id` (links the segments of one game run), `ended_at`,
     `server_name`, `build`, `pid`, `perf_n`, `ping_n`, `end_reason`, `mods_json` and
     `last_seen_at` (the heartbeat used for launcher-restart recovery).
   - **New tables:**
     - `crashes`: links a crash to its session, with the server, profile, mods and build
     - `state`: the active profile and mod set, persisted across restarts
   - **Extra commands** beyond the five listed in the spec: `status`, `by_period`, `by_build`,
     `perf_trend`, `import_crashes`, `export`, `reveal_export` and `clear`.
   - **Session rule, as implemented:**
     - A new server splits the session (`server_change`).
     - A reconnect to the same server does not split it.
     - Time spent in the menu after a disconnect becomes its own session with no server. If it is
       shorter than 60 s and the game then exits, it is folded back into the previous session.
