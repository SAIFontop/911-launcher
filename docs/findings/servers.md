# Findings — servers session (wave 2)

Verified on the user's machine on 2026-12-17, **read-only**. Nothing under `%LOCALAPPDATA%\FiveM`
was written. Network: one GET of the full list, one `single/` call, `info/dynamic/players.json` of
one public server, two DB-IP downloads. Raw responses stayed in the session scratchpad; only
anonymised samples are committed (`crates/l911-servers/tests/fixtures/`).

## 1. Master list stream (SYSTEM.md 2.1 ⚑)

| Item | Spec said | Reality |
|---|---|---|
| URL | `https://servers-frontend.fivem.net/api/servers/streamRedir/` | **404** (`not found`, Akamai). The FiveM client itself (`FiveM.app\citizen\ui.zip` → `app/assets/WorkerSource.worker-*.js`, `BASE_URL`) now uses **`https://frontend.cfx-services.net/api/servers/streamRedir/`**. |
| Redirect | — | `302` → `/api/servers/stream/<unix-ts>/`. `HEAD` on `streamRedir` returns 404; only `GET` works. |
| Body | protobuf with length prefix | `Content-Encoding: gzip`, `Content-Type: application/json` (wrong, it is binary). 6.0 MB gzip → 19.8 MB. |
| Framing | "length before each message" | **4-byte little-endian `u32` length**, then one `master.Server` message. The client rejects frames > 65 535 bytes (largest seen: 31 193). |
| Count | ~30k | **31 672** frames: `gta5` 28 989, `rdr3` 2 039, `gta5enhanced` 644 (`vars.gamename`). The client filters by `gamename`; we keep `gta5` only (legacy FiveM, see core findings §1). |

### Schema (from the client's generated protobufjs decoder, checked against the bytes)
```
master.Server     { 1 EndPoint: string (the cfx.re join code), 2 Data: ServerData }
master.ServerData { 1 svMaxclients:int32, 2 clients:int32, 3 protocol:int32, 4 hostname,
                    5 gametype, 6 mapname, 8 resources:repeated string, 9 server (version),
                    10 players:repeated Player, 11 iconVersion:int32, 12 vars:map<string,string>,
                    16 enhancedHostSupport:bool, 17 upvotePower:int32, 18 connectEndPoints:repeated string,
                    19 burstPower:int32 }
master.Player     { 1 name, 2 identifiers:repeated, 3 endpoint, 4 ping:int32, 5 id:int32 }
```
Written to `crates/l911-servers/proto/master.proto`; types generated with `prost-build` through
`protox` (pure Rust, no `protoc` needed on the build machine).

### What the stream does **not** carry
- **`resources`: empty for all 31 672 servers. `players`: empty for all.** → framework / anticheat
  cannot be detected from the list; they are detected from `single/` or `info.json` when a server
  is opened, joined or favorited, then stored in `servers.db` and shown in the list from there.
  Spec 2.1 "search by player name on `players` from the API" is therefore only possible for servers
  whose details were fetched; the list-wide player search is **not possible** from this API.
- `clients` (field 2) is omitted when 0 (proto3 default): present on 7 283 servers.
- `iconVersion` absent everywhere; the icon is `vars.icon_url`.
- No `sv_pureLevel`, `onesync_enabled`, `discord` in list vars. List vars seen:
  `peak_players, gamename, sv_projectName, sv_projectDesc, sv_enforceGameBuild, sv_scriptHookAllowed,
  tags (comma list), locale, sv_appearAllowlisted, icon_url, premium, banner_detail,
  sv_allowlistInstructions, banner_connecting, activitypubFeed`.

### `connectEndPoints`
- Present on every server, always exactly **one** entry.
- `ip:port`: 27 598. URL (`https://…/`): 4 074, of which 3 084 are `https://<label>.users.cfx.re/`
  (Cfx relay), ~256 are an IP inside a URL, the rest are protection/proxy providers
  (`playflare.org`, `cdn-playflare.net`, `shieldcore.io`, `fiveshield.co`, `evo-shield.com`,
  `evo-filter.com`, `hynoshield.com`, `xdpfilter.net`, …) or the community's own domain.
- `rules/proxies.json` lists the relay/provider domains seen here plus Cloudflare ranges/ASN.

## 2. Single server (`/single/<code>`)
- Same host: `https://frontend.cfx-services.net/api/servers/single/<code>`; `Cache-Control: public, max-age=60`.
- JSON `{ EndPoint, Data }`. `Data` keys: `hostname, gametype, mapname, clients, sv_maxclients,
  svMaxclients, server, enhancedHostSupport, vars, resources, requestSteamTicket, selfReportedClients,
  players, ownerID, private, fallback, connectEndPoints, lastSeen (RFC 3339), upvotePower, burstPower,
  ownerName, ownerProfile, suspendedTill, ownerAvatar, support_status`.
- `vars` here are the full server convars: `sv_pureLevel`, `onesync_enabled`, `discord_link`,
  `sv_enforceGameBuild`, `sv_defaultGameBuild`, `sv_maxClients`, `txAdmin-version`, … (26 keys on the sample).
- `players[]` = `{ name, id, ping, endpoint, identifiers }`. Endpoints are masked by the server
  (`127.0.0.1…`) and `identifiers` were empty, but names are other people's data: **never stored**,
  only passed through to the players tab and dropped.

## 3. `info.json` / `dynamic.json` / `players.json`
- `info.json`: `{ enforceSteamAuth, enhancedHostSupport, icon (base64 PNG), resources[], server, vars{}, version }`.
  `vars` match the `single/` vars (with `Discord` capitalised on this server).
- `dynamic.json`: `{ clients: number, gametype, hostname, iv, mapname, sv_maxclients: **string** }`
  → parsed leniently (number or string).
- `players.json`: array of `{ endpoint, id, identifiers, name, ping }` (2 048 entries, 150 KB).
- The first `info.json` request was **reset by the server** (protection); the retry worked. Direct
  fetches therefore use a 3 s timeout, one retry, and fall back to `single/`.
- Endpoints given as URLs (relays/proxies) are queried at `<url>info.json` etc.; `cfx.re` relays
  are not queried directly — `single/` is used instead.

## 4. CitizenFX logs (SYSTEM.md 2.1.3 ⚑)
`FiveM.app\logs\CitizenFX_log_<date>T<time>.log`, 6 files (59–88 KB). Line format:
```
[<ms since start, right-aligned>] [<process tag, right-aligned 14>] <thread>/ <message>
```
Process tags seen: `FiveM`, `DumpServer`, `ROSLauncher`, `b3889_GTAProce`, `b3258_GTAProce` (truncated
`b<exe build>_GTAProcess`). Thread names contain spaces (`UV loop: httpClient`), so the message
starts after the first `"/ "`.

Lines that exist on this machine (IPs and the user path replaced):

| Meaning | Message (verified) |
|---|---|
| launch with a target | `hello from "C:\Users\<user>\AppData\Local\FiveM\FiveM.exe" -b3095   -switchcl:1716 "fivem://connect/<ip>:30120"` (logged by `FiveM` and again by the game process) |
| connect started | `OnConnectionProgress: Requesting server variables...` |
| build switch | `Switching from build 3889 to build 3095 (exe 3258)...` → FiveM restarts with `-b<build>` |
| handshake | `OnConnectionProgress: Requesting authentication ticket...`, `Handshaking with server...`, `<resource>: Deferring connection...` |
| accepted | `OnConnectionProgress: Requesting server endpoints...`, `Requesting server permissions...`, then `Server feature policy is [onesync][onesync_big]…` |
| loading | `OnConnectionProgress: Downloading content`, `Downloading content manifest (… kB)` |
| rejected | `OnConnectionError: Connection rejected by server: <server text>` |

- The **only place an address appears** is the launch target in the `hello from` line. Joins made from
  FiveM's own in-game browser log no address at all.
- The two connect targets on this machine: one matches a listed server's `connectEndPoints`
  (its `sv_enforceGameBuild` = 3095 = the `-b3095` flag); the other server is no longer listed.
- **Not present on this machine:** a line after the content download (no session reached gameplay in
  these logs), any disconnect/quit line, any pure-level line. pureLevel therefore comes from the API,
  not from the log.

Decisions (`rules/log_patterns.json`):
- `ServerConnected` is published on `Server feature policy is …` (verified: the server has accepted the
  client), with endpoint = launch target (else the target of our own `JoinRequested`), build from
  `-b`/`Switching … to build N`, onesync from the policy, key/name/pureLevel from the matching listed server.
- `ServerDisconnected` on `OnConnectionError` (reason = the text, verified), when the game exits
  (`GameExited`, reason `game_exited`), or when a new log file starts.
- Two common upstream lines (`Received connectOK`, `Disconnecting`) are included with `"verified": false`
  and are only used as extra signals; they need confirmation on a session that reaches gameplay.
- Raw log lines are never stored; samples in tests are rebuilt with TEST-NET addresses.

## 5. Geo / ASN
DB-IP Lite `dbip-country-lite-2026-12.mmdb` (8.4 MB) and `dbip-asn-lite-2026-12.mmdb` (9.7 MB),
CC BY 4.0, bundled gzip-compressed in `crates/l911-servers/data/` (4.2 + 5.3 MB) and decompressed once
in memory. Attribution: `crates/l911-servers/data/ATTRIBUTION.md` (must also appear in the app's About
screen → request). Lookups only for addresses the API announced or this client connected to.

## 6. Implementation plan (short)
1. `proto/master.proto` + `stream.rs` (frame reader, gta5 filter, `Server` model) + `cache/servers.bin`
   (the raw stream, gzip) so the list is there instantly at start.
2. `rules.rs` (frameworks / anticheat / proxies / log patterns, embedded defaults, overridable from
   `%LOCALAPPDATA%\911Launcher\rules\`), `classify.rs` (direct / relay / cdn_proxy / private), `geo.rs`.
3. `db.rs` (`servers.db` per spec) — favorites, samples (5 min, 7 d → hourly, 90 d purge, 7×24 peak),
   changes, known endpoints.
4. `index.rs` — in-memory search index (fuzzy + filters + sort + paging), < 50 ms on 30k (tested).
5. `api.rs` — HTTP client: ≤ 4 parallel API requests (semaphore), backoff on 429, 60 s response cache.
6. `logs.rs` — LogTailer (newest file, incremental reads, new-file detection) → `ServerConnected/Disconnected`.
7. `service.rs` — background: list refresh every 10 min, favorites every 60 s, samples every 5 min,
   change detection + `Notify`, auto-queue; preflight step `servers.status` (order 20).
8. Commands per spec + `ipc.gen.ts`; UI page (grid, filters, drawer, list mode) and `source.ts`.

## 7. Verified in the real app (2026-12-17, `tauri dev`, debug build)
- Live list: 31 508 frames → **28 842** `gta5` servers, 166 146 players; decode + index in ~2 s.
  Restart: the list is back instantly from `cache/servers.bin`; no network while it is < 10 min old.
- Search over the full list (debug build): 2–7 ms per query (`roleplay` → 3 209 hits in 7 ms);
  country + framework filter 1.7 ms. Unit test asserts < 50 ms on 30k synthetic servers (best of 3).
- `get`: single API + TCP ping in parallel; ping to the top Brazilian servers ≈ 340 ms from this machine.
- Default view hides empty servers (6 445 of 28 842 have players).
- **Placeholder player lists exist:** a 1 900-player server returned every entry as `id 0`,
  `"Player"`, ping 0. Treated as "hidden" (`servers.players_hidden`), never shown as rows.
- External banners: some return 403/404 or bad certs; `ServerArt` falls back to generated art.
- Screenshots: `docs/screens/servers/` (1280 × 760, CSS pixels). Player names never appear in them.
- Play/PLAY still runs the **mock** preflight (`launcher` part of the DataSource is not wired yet,
  see `docs/requests/servers.md` §1); the server data on Play is real.
