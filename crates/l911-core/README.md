# l911-core — integration guide for section plugins

`l911-core` is the shared foundation of SYSTEM.md part 1. Every section crate (`l911-servers`,
`-files`, `-mods`, `-repair`, `-crash`, `-perf`, `-stats`) is a Tauri plugin that talks to the
rest of the app **only** through the `Core` object described here. Every snippet below is
compiled and run by a test (paths given), so it is known to work.

| Need | API | Module |
|---|---|---|
| reach core | `app.core()` / `State<CoreState>` | `tauri_glue` |
| events | `core.events.publish(..)` / `.subscribe()` | `events` |
| PLAY hooks | `core.preflight.register(Arc<dyn PreflightStep>)` | `preflight` |
| temporary changes | `ctx.temp_change_files(..)`, `core.journal.register_undo(..)` | `preflight`, `journal` |
| safe writes | `core.ensure_can_write()?` then `core.backups.capture(..)` | `game`, `backup` |
| FiveM paths | `core.require_paths()?` | `paths` |
| own data dirs | `core.dirs.db_file("servers")`, `core.dirs.cache` | `paths::AppDirs` |
| settings | `impl SectionSettings`, `core.settings.register::<T>()` | `settings` |
| errors | `IpcResult<T>` = `Result<T, ErrorPayload>` | `error` |
| background work | `l911_core::services::spawn_supervised(..)` | `services` |
| admin actions (perf) | `core.helper.set_power_plan(..)` … | `helper` |

Add to your crate's `Cargo.toml` only what you use: `l911-core`, `tauri`, `serde`, `tokio` are
already there; add `specta.workspace = true`, `tauri-specta.workspace = true`,
`specta-typescript.workspace = true` for typed IPC (§9).

---

## 1. Getting core

The app does `tauri::Builder::manage(Arc<Core>)` **before** registering any plugin
(`src-tauri/src/lib.rs`), so core is available in your plugin's `setup` and in every command.
Plugins' `setup` run during `build()`, before the app's own `setup` (which then replays the journal
and starts core services) — verified in `src-tauri/tests/app.rs::core_reachable_from_plugin_setup…`.

```rust
use l911_core::{CoreExt, CoreState};
use tauri::{plugin::{Builder, TauriPlugin}, Runtime, State};

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("l911-servers")
        .invoke_handler(ipc::<R>().invoke_handler())          // see §9
        .setup(|app, _api| {
            let core = app.core();                              // Arc<Core>
            core.preflight.register(Arc::new(ServerStatusStep::new(/* your state */)));
            core.settings.register::<ServersSettings>();
            // app.manage(YourSectionState { .. });             // your own state, as usual
            Ok(())
        })
        .build()
}

#[tauri::command]
async fn list(core: State<'_, CoreState>) -> l911_core::IpcResult<Vec<Server>> { /* core.… */ }
```

`app.try_core()` returns `Option` if you prefer not to panic.

## 2. Events (`EventBus`, SYSTEM.md 1.7)

```rust
use l911_core::events::{CoreEvent, EndpointKind};
core.events.publish(CoreEvent::ServerConnected {
    endpoint: "1.2.3.4:30120".into(), endpoint_kind: EndpointKind::Direct,
    server_key: Some("abc123".into()), server_name: None, build: Some(3258), pure_level: Some(1),
    at: l911_core::now_ms(),
});

let mut rx = core.events.subscribe();
tauri::async_runtime::spawn(async move {
    loop {
        match rx.recv().await {
            Ok(CoreEvent::GameExited { pid, duration_s, .. }) => { /* … */ }
            Ok(_) => {}
            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue, // keep reading
            Err(_) => break,
        }
    }
});
```

- Every event is also sent to the UI as Tauri event **`l911://event`** with payload
  `{ "type": "<Variant>", "data": { … } }` (TS type `CoreEvent` in `ui/src/lib/ipc/core.gen.ts`).
  `PreflightStep` is additionally sent as **`preflight://step`**.
- Timestamps (`at`) are Unix **milliseconds** (`l911_core::now_ms()`).
- Subscribe in `setup` (or before the action you wait for): a receiver only sees events sent after
  it was created. Capacity is 1024; a slow receiver gets `Lagged(n)` and must keep reading.
- Section-local UI events (e.g. `servers://updated`) are emitted directly with `app.emit(..)`.
  A **new cross-section event** is a change to core: request it in `docs/requests/<section>.md`.

## 3. Preflight steps (PLAY pipeline, SYSTEM.md 1.5)

```rust
use l911_core::{async_trait, ErrorPayload, PreflightCtx, PreflightStep, StepOutcome};
use l911_core::preflight::{order, ServerHint};

struct ServerStatusStep { /* your state */ }

#[async_trait]
impl PreflightStep for ServerStatusStep {
    fn id(&self) -> &str { "servers.status" }
    fn order(&self) -> u16 { order::SERVER_STATUS }      // 20
    // fn critical(&self) -> bool { false }              // default: failure = "skipped", PLAY continues
    // fn modifies_game_files(&self) -> bool { false }   // true → skipped when joining a running game
    async fn run(&self, ctx: &PreflightCtx) -> Result<StepOutcome, ErrorPayload> {
        let target = ctx.target.as_ref();                // validated JoinTarget, None for plain launch
        ctx.set_server(ServerHint { required_build: Some(3258), pure_level: Some(1), ..Default::default() });
        Ok(StepOutcome::Ok(Some("info.json ok".into())))  // or Warning(..) / Skipped(..)
    }
}
```

Slots (`preflight::order`): 10 game check (core) · 20 servers · 30 build (core, reads
`ctx.server().required_build`) · 40 mods compat · 50 profile · 60 cache · 70 perf · 80 launch (core)
· 90 follow (core). Same id = replace. Each step's progress is published as `PreflightStep`
(`running` → `ok|warning|skipped|failed|rolled_back`).

**Failure rules** (tested in `tests/preflight.rs`): a non-critical step that returns `Err` is
reported `skipped` and its own journal entries are undone; a critical one aborts PLAY and every
completed step is rolled back in reverse (`rollback()` + its journal entries).

**Cancel** (`core.preflight.cancel(session_id)`, UI command `core_preflight_cancel`): allowed while
the run is before the launch slot (order < 80). The step in flight is dropped at its next `.await`
(write steps so that being dropped mid-way is safe: journal **before** changing, as above), then it
and every completed step are rolled back like a critical failure; the report's error is
`core.preflight_cancelled`. From the launch step on, cancel returns `false`.

**UI mapping:** the Play screen shows nine fixed steps and maps each backend step **by its order
slot** (`ui/src/lib/data/preflight-map.ts`); stay inside your slot (e.g. 40–49 for mods compat).

### Temporary changes (journal)

Anything that must be undone after the session (or after a crash) goes through the journal
**before** it is done:

```rust
// Files: back up + journal a restore in one call; then change the files freely.
ctx.temp_change_files(self.id(), vec![mod_path.clone()], "disable blocked.rpf").await?;
std::fs::rename(&mod_path, &staging)?;      // undone automatically after GameExited

// Non-file changes: journal your own kind and register its undo handler once (in setup).
ctx.journal(self.id(), "perf.power_plan", "power plan → high", serde_json::json!({ "previous": guid }))?;

struct PowerPlanUndo(Arc<Core>);
#[l911_core::async_trait]
impl l911_core::journal::UndoHandler for PowerPlanUndo {
    async fn undo(&self, e: &l911_core::journal::JournalEntry) -> Result<(), ErrorPayload> {
        let prev = e.payload["previous"].as_str().unwrap_or_default();
        Ok(self.0.helper.restore_power_plan(Some(prev)).await?)
    }
}
core.journal.register_undo("perf.power_plan", Arc::new(PowerPlanUndo(core.clone())));
```

After a successful PLAY, core waits for FiveM to run and close, then reverts the session
(`journal.revert_scope(session_id)`). On startup, after all plugins' `setup`, core replays any
entry left by a crash (`Core::recover`); entries it cannot undo yet are retried when FiveM closes.
Outside PLAY use `core.journal.record(SCOPE_MANUAL, None, kind, …)` and `complete(id)` when done.

## 4. Writing FiveM files (PLAN.md rules 4 & 5)

```rust
core.ensure_can_write()?;                                    // core.game_running if FiveM/the game runs
let backup = core.backups.capture_async(vec![path.clone()], "edit visualsettings".into(), "files".into()).await?;
l911_core::fsutil::write_atomic(&path, &bytes)?;             // temp file + rename
```

- `core.is_running()` / `core.game.is_running()` is lock-free; check it right before writing.
- `BackupStore`: `capture`, `restore(id, only)` (refuses while running, snapshots the current state
  first → `RestoreReport.pre_restore_backup_id`, verifies hashes), `list(path)`, `get`, `verify`,
  `gc(GcPolicy)`, `pin(id, "mod:<id>")` / `unpin` (pinned backups survive gc), `object_path(hash)`
  (read a stored version, e.g. for a diff). Blocking methods; `*_async` variants for commands.
- Capturing a path that does not exist records `hash: null` → restore deletes it (new files a mod adds).
- Capturing a directory makes restore exact for that directory (files added later are removed).

## 5. Paths and data dirs

```rust
let p = core.require_paths()?;   // FiveMPaths or core.fivem_not_found
p.fivem_app; p.fivem_exe; p.citizenfx_dir; p.citizenfx_ini; p.gta_path; p.builds; p.update_channel;
p.citizen_dir(); p.data_dir(); p.logs_dir(); p.crashes_dir(); p.mods_dir();
core.dirs.db_file("servers");    // %LOCALAPPDATA%\911Launcher\db\servers.db
core.dirs.cache;                 // banners, server list cache…
```

Real layout and caveats: `docs/findings/core.md` (e.g. `FiveM.exe` is the parent of `FiveM.app`,
`builds` = builds the client supports, not downloaded ones).
`FiveMUpdated` → paths are re-discovered automatically.

## 6. Settings (SYSTEM.md 1.9)

```rust
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize, specta::Type)]
#[serde(default)]
pub struct ServersSettings { pub refresh_minutes: u32 }

impl l911_core::SectionSettings for ServersSettings {
    const SECTION: &'static str = "servers";   // settings/servers.json
    const VERSION: u32 = 1;                     // bump + override `migrate(from, json)` on breaking change
}

core.settings.register::<ServersSettings>();   // in setup: enables core_settings_get/set("servers")
let s: ServersSettings = core.settings.load()?;
core.settings.update::<ServersSettings>(|s| s.refresh_minutes = 5)?;
```

## 7. Errors (SYSTEM.md 1.10)

Every command returns `IpcResult<T>`; the UI receives `{ code, message_key, detail }` and shows the
translation of `message_key` (`errors.<code>`).

```rust
#[derive(Debug, thiserror::Error)]
pub enum ServersError { #[error("server did not answer in {0} ms")] Timeout(u64) }

impl From<ServersError> for l911_core::ErrorPayload {
    fn from(e: ServersError) -> Self {
        let code = match e { ServersError::Timeout(_) => "servers.timeout" };
        l911_core::ErrorPayload::new(code, Some(e.to_string()))
    }
}
```

`CoreError` converts the same way (`?` works). Logs: use `tracing::{info, warn, error}`; they go to
`%LOCALAPPDATA%\911Launcher\logs\911launcher.<UTC date>.log` (14 kept).

## 8. Background services and the helper

```rust
let core2 = core.clone();
l911_core::services::spawn_supervised("crash_watcher", core.events.clone(), move || {
    let core = core2.clone();
    async move { /* loop forever */ }
});   // a panic is logged and the service restarted, max 3 times per minute
```

Elevated actions (perf) go through `core.helper` — UAC is shown on first use:
`set_power_plan(guid) -> previous`, `restore_power_plan(Option<guid>)`, `purge_standby_list()`,
`set_process_priority(pid, PriorityLevel)` (FiveM/GTA processes only).
`start_presentmon`, `stop_presentmon`, `set_nvidia_profile`, `restore_nvidia_profile` currently
return `core.not_implemented`: the perf session implements them in `crates/l911-helper/src/win.rs`
(through a request to the manager, since the helper is a shared crate).

## 9. Typed IPC for your section (`ui/src/features/<section>/ipc.gen.ts`)

Same tool as core (`tauri-specta` rc.30 + `specta` rc.29, pinned in the workspace). Pattern
(compiled and exported in `src-tauri/tests/app.rs::section_pattern_generates_plugin_bindings`):

```rust
// crates/l911-servers/src/lib.rs
#[derive(serde::Serialize, specta::Type)]
pub struct Server { pub key: String, pub clients: u32 }

#[tauri::command]
fn ping() -> &'static str { "servers ok" }

#[tauri::command]
async fn list(core: tauri::State<'_, l911_core::CoreState>) -> l911_core::IpcResult<Vec<Server>> { todo!() }

pub fn ipc<R: tauri::Runtime>() -> tauri_specta::Builder<R> {
    tauri_specta::Builder::<R>::new()
        .plugin_name("l911-servers")                       // → invoke("plugin:l911-servers|list")
        .commands(tauri_specta::collect_commands![ping, list])
        .disable_serde_phases()                            // same settings as core.gen.ts
        .dangerously_cast_bigints_to_number()
}

pub fn init<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R> {
    tauri::plugin::Builder::new("l911-servers").invoke_handler(ipc::<R>().invoke_handler()) /* .setup(..) */ .build()
}

#[cfg(test)]
mod ipc_bindings {
    #[test]
    fn ipc_bindings_up_to_date() {
        let target = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/features/servers/ipc.gen.ts");
        let tmp = tempfile::tempdir().unwrap();
        let fresh = tmp.path().join("ipc.gen.ts");
        super::ipc::<tauri::Wry>()
            .export(specta_typescript::Typescript::default().header("// @generated — L911_WRITE_BINDINGS=1 cargo test -p l911-servers ipc_bindings\n"), &fresh)
            .unwrap();
        let fresh = std::fs::read_to_string(fresh).unwrap().replace("\r\n", "\n");
        if std::env::var_os("L911_WRITE_BINDINGS").is_some() {
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            std::fs::write(&target, &fresh).unwrap();
        } else {
            let old = std::fs::read_to_string(&target).unwrap_or_default().replace("\r\n", "\n");
            assert!(old == fresh, "stale bindings: L911_WRITE_BINDINGS=1 cargo test -p l911-servers ipc_bindings");
        }
    }
}
```

- Keep `build.rs` `COMMANDS` in sync with the commands (Tauri generates the plugin permissions from it).
- `cargo add --dev tempfile` (workspace: `tempfile.workspace = true`).
- Generate: `L911_WRITE_BINDINGS=1 cargo test -p l911-<section> ipc_bindings`; plain `cargo test`
  fails when the file is stale.
- Core types your commands return (e.g. `ErrorPayload`, `BackupSummary`) are emitted into your
  file too; for shared ones prefer importing from `@/lib/ipc/core.gen` in UI code.
- Command arguments are camelCase on the JS side (`allow_running` → `allowRunning`); struct fields
  stay snake_case (serde default).

## 10. Testing your section against core

Build a real `Core` on a temp dir with fake processes and a fake launcher (see
`tests/preflight.rs::env()`):

```rust
let core = l911_core::Core::new(l911_core::CoreConfig {
    dirs: l911_core::AppDirs::new(tmp.join("911Launcher")),
    path_roots: Some(l911_core::paths::PathRoots { local_appdata: tmp.join("Local"), appdata: tmp.join("Roaming") }),
    launcher: Arc::new(MyFakeLauncher::default()),
    process_source: Arc::new(|| Box::new(NoProcs)),
    helper_exe: "none".into(),
    helper_launch: l911_core::helper::HelperLaunch::Unelevated,
})?;
core.game.observe(&[ProcInfo { pid: 1, name: "FiveM.exe".into(), start_time: 0, exe: None }], &mut NoProcs); // "FiveM running"
```

Never point tests at the real `%LOCALAPPDATA%\FiveM`.
