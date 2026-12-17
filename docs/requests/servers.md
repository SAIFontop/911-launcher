# Requests from the servers session (wave 2)

Branch `claude/wave2-servers-cd7945`. Each item touches files outside `crates/l911-servers/`,
`ui/src/features/servers/` and `rules/{frameworks,log_patterns,proxies}.json`.

## Needed for real joins

1. **Wire `launcher.play` to the real join.** `ui/src/lib/data/index.ts` still takes `launcher` from
   the mock, so PLAY (Play page and the servers drawer) runs the fake pipeline. The servers side is
   ready: `commands.join(key, allowRunning)` in `ui/src/features/servers/ipc.gen.ts` runs
   `core.join` with the right target (`ip:port` only when the API announced it, else
   `cfx.re/join/<key>`), and the core already emits `preflight://step`. What is missing is a
   `DataSource["launcher"]` that maps `PreflightStepEvent.step` ids to `PREFLIGHT_STEPS`
   (`servers.status` → `server`, …) and `GameStarted/GameExited` → `game-started/game-exited`.
   That mapping belongs to the Play/core owner.
2. **`Framework` in `ui/src/lib/models.ts`: add `"Unknown"`.** The stream carries no resources, so most
   servers are `Unknown` until their details load (findings §1). The servers adapter casts it today
   (`ui/src/features/servers/adapt.ts`, `fw()`); the Play hero prints the raw value.

## Notifications

3. The service publishes `CoreEvent::Notify` with title `server_change` (favorite changed build,
   pureLevel, server version, resources or address) and `slot_free` (auto-queue result). The message is
   JSON: `{"key","name","changes":[{"field","old","new"}]}` / `{"key","state"}`. The notifications UI
   (`notify.pureLevelChanged`, `notify.slotFree`) needs to read those; the i18n keys exist.

## Shared files I edited (please review when merging)

4. `ui/src/i18n/en.json`, `ui/src/i18n/ar.json`: one new top-level block **`srv`** appended at the end
   (no existing key changed). Parity / hard-coded tests pass.
5. `Cargo.lock`: prost 0.14, protox 0.10, reqwest 0.13 (native-tls, gzip), rusqlite 0.37 (bundled),
   maxminddb 0.34, flate2, regex, chrono, futures.

## Workspace / app

6. **rusqlite** is a direct dependency of `l911-servers` (0.37, `bundled`). `rusqlite` links
   `sqlite3`; if another crate adds a different `rusqlite`/`libsqlite3-sys` major the build fails
   (`links` conflict). Suggest pinning `rusqlite = { version = "0.37", features = ["bundled"] }` in
   `[workspace.dependencies]` and using `.workspace = true` everywhere.
7. **App tests stay offline.** The servers plugin starts its services in `setup`, but the first
   network refresh waits for the first UI request (`list`/`facets`/`status`/`summaries`/
   `favorites`/`get`), so `src-tauri/tests/app.rs` never reaches the API. Nothing to change; noted so
   nobody adds a `list` invoke to those tests without expecting network.
8. **Command palette server search.** `Shell.tsx` searches `useServers()` (favorites + recent + top 8).
   For the full list use `commands.list(query, {}, "relevance", {offset:0, limit:8})` from
   `ui/src/features/servers/api.ts` (< 50 ms over ~29k servers).
9. **`useSelectedServer`** looks the selected key up inside `servers.list()`. The servers source adds
   the selected and recent keys to `list()` so this works, but `useServer(key)` (→ `servers.get`) would
   be the direct way.
10. **Bundled rules.** `rules/*.json` are compiled into the binary (`include_str!`); an override file
    in `<app data>/rules/` wins when it parses. No bundling change needed unless the manager wants the
    files shipped next to the exe for user edits.
11. **About / licences screen:** DB-IP attribution is required (CC BY 4.0):
    "IP Geolocation by DB-IP — https://db-ip.com" (`crates/l911-servers/data/ATTRIBUTION.md`).
12. **Windows test runner:** `crates/l911-servers/build.rs` embeds the Common-Controls v6 manifest into
    this package's own test binaries (they link Tauri → `TaskDialogIndirect`, else
    `STATUS_ENTRYPOINT_NOT_FOUND`). Other section crates with tests that touch `tauri::test` will need
    the same 4 lines.

## Spec corrections for docs/SYSTEM.md 2.1 (details in docs/findings/servers.md)

13. List URL is `https://frontend.cfx-services.net/api/servers/streamRedir/` (old host 404s).
14. The stream has **no resources, no players, no iconVersion, no pureLevel/onesync/discord**:
    framework from resources needs `single/` or `info.json`; tags are only a weak fallback
    (`framework_source: "tags"`). Player-name search over all servers is impossible.
15. CitizenFX logs have no explicit "connected" line: `ServerConnected` fires on
    `Server feature policy is …`; disconnect comes from `OnConnectionError`, `GameExited`, or a new
    log file. The log tailer lives in `l911-servers` (`servers_log_tailer` service).
16. Some servers publish placeholder player lists (every entry `id 0`, `"Player"`, ping 0); these
    are shown as "hidden".
