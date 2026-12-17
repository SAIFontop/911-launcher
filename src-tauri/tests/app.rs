//! App wiring on Tauri's mock runtime with the real `tauri.conf.json` + capabilities.

use l911_core::game::{ProcInfo, ProcessSource};
use l911_core::helper::HelperLaunch;
use l911_core::launch::ProcessLauncher;
use l911_core::paths::{AppDirs, PathRoots};
use l911_core::{async_trait, Core, CoreConfig, CoreExt, ErrorPayload, PreflightCtx, PreflightStep, StepOutcome};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{get_ipc_response, mock_builder, MockRuntime, INVOKE_KEY};
use tauri::webview::InvokeRequest;
use tauri::{App, WebviewWindow, WebviewWindowBuilder};

struct NoProcs;
impl ProcessSource for NoProcs {
    fn snapshot(&mut self) -> Vec<ProcInfo> {
        vec![]
    }
}

fn test_core(dir: &std::path::Path) -> Arc<Core> {
    Core::new(CoreConfig {
        dirs: AppDirs::new(dir.join("911Launcher")),
        path_roots: Some(PathRoots { local_appdata: dir.join("L"), appdata: dir.join("R") }),
        launcher: Arc::new(ProcessLauncher),
        process_source: Arc::new(|| Box::new(NoProcs)),
        helper_exe: PathBuf::from("none"),
        helper_launch: HelperLaunch::Unelevated,
    })
    .unwrap()
}

/// What a section's plugin does in its `setup`.
struct SectionStep;
#[async_trait]
impl PreflightStep for SectionStep {
    fn id(&self) -> &str {
        "probe.step"
    }
    fn order(&self) -> u16 {
        45
    }
    async fn run(&self, _ctx: &PreflightCtx) -> Result<StepOutcome, ErrorPayload> {
        Ok(StepOutcome::Ok(None))
    }
}

fn build(dir: &std::path::Path, reached: Arc<AtomicBool>) -> (App<MockRuntime>, WebviewWindow<MockRuntime>) {
    let app = build_app(dir, reached);
    let w = WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
    (app, w)
}

fn build_app(dir: &std::path::Path, reached: Arc<AtomicBool>) -> App<MockRuntime> {
    let probe = tauri::plugin::Builder::<MockRuntime>::new("probe")
        .setup(move |app, _api| {
            // Exactly the pattern documented for sections in crates/l911-core/README.md.
            let core = app.try_core().expect("core must be managed before plugin setup runs");
            core.preflight.register(Arc::new(SectionStep));
            let _rx = core.events.subscribe();
            reached.store(true, Ordering::SeqCst);
            Ok(())
        })
        .build();
    launcher_911_lib::configure(mock_builder(), test_core(dir))
        .plugin(probe)
        .build(tauri::generate_context!())
        .expect("app builds")
}

fn invoke(w: &WebviewWindow<MockRuntime>, cmd: &str, body: serde_json::Value) -> Result<serde_json::Value, serde_json::Value> {
    get_ipc_response(
        w,
        InvokeRequest {
            cmd: cmd.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "http://tauri.localhost".parse().unwrap(),
            body: InvokeBody::Json(body),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        },
    )
    .map(|b| b.deserialize::<serde_json::Value>().unwrap())
}

#[test]
fn core_reachable_from_plugin_setup_and_all_plugins_answer_ping() {
    let dir = tempfile::tempdir().unwrap();
    let reached = Arc::new(AtomicBool::new(false));
    let (app, w) = build(dir.path(), reached.clone());
    assert!(reached.load(Ordering::SeqCst), "probe plugin setup ran with core available");
    assert!(app.core().preflight.steps().iter().any(|(id, _)| id == "probe.step"));

    for (section, answer) in [
        ("servers", "servers ok"),
        ("files", "files ok"),
        ("mods", "mods ok"),
        ("repair", "repair ok"),
        ("crash", "crash ok"),
        ("perf", "perf ok"),
        ("stats", "stats ok"),
    ] {
        let r = invoke(&w, &format!("plugin:l911-{section}|ping"), serde_json::json!({}));
        assert_eq!(r, Ok(serde_json::json!(answer)), "{section}");
    }
}

#[test]
fn app_commands_answer_with_typed_payloads() {
    let dir = tempfile::tempdir().unwrap();
    let (_app, w) = build(dir.path(), Arc::new(AtomicBool::new(false)));

    let status = invoke(&w, "core_status", serde_json::json!({})).unwrap();
    assert_eq!(status["game"]["state"], "idle");
    assert_eq!(status["paths_error"]["code"], "core.fivem_not_found");
    assert!(status["preflight_steps"].as_array().unwrap().iter().any(|s| s["id"] == "core.launch"));

    let app_settings = invoke(&w, "core_settings_get", serde_json::json!({ "section": "app" })).unwrap();
    assert_eq!(app_settings["language"], "ar");
    let mut changed = app_settings.clone();
    changed["language"] = "en".into();
    let saved = invoke(&w, "core_settings_set", serde_json::json!({ "section": "app", "value": changed })).unwrap();
    assert_eq!(saved["language"], "en");
    let bad = invoke(&w, "core_settings_get", serde_json::json!({ "section": "nope" })).unwrap_err();
    assert_eq!(bad["code"], "core.settings");

    let err = invoke(&w, "core_join", serde_json::json!({ "target": "1.2.3.4:1;calc", "allowRunning": false })).unwrap_err();
    assert_eq!(err["code"], "core.invalid_target");
    assert_eq!(err["message_key"], "errors.core.invalid_target");

    let list = invoke(&w, "core_backups_list", serde_json::json!({})).unwrap();
    assert_eq!(list, serde_json::json!([]));
    let err = invoke(&w, "core_backup_restore", serde_json::json!({ "id": "missing" })).unwrap_err();
    assert_eq!(err["code"], "core.backup_not_found");
}

#[test]
fn about_commands_report_build_components_and_update_state() {
    let dir = tempfile::tempdir().unwrap();
    let (_app, w) = build(dir.path(), Arc::new(AtomicBool::new(false)));

    let info = invoke(&w, "app_info", serde_json::json!({})).unwrap();
    assert_eq!(info["build"]["version"], l911_core::VERSION);
    assert_eq!(info["build"]["profile"], "debug");
    let ids: Vec<_> = info["components"].as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap().to_string()).collect();
    assert_eq!(ids, ["helper", "presentmon", "gtaformats"]);
    // The test core's helper exe is "none": reported missing, never started.
    assert_eq!(info["components"][0]["state"], "missing");

    // No updater plugin on the mock runtime: the check answers instead of failing.
    let upd = invoke(&w, "app_update_check", serde_json::json!({})).unwrap();
    assert_eq!(upd["state"], "disabled");
    assert_eq!(upd["current"], l911_core::VERSION);
}

#[test]
fn core_bindings_are_up_to_date() {
    let committed = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../ui/src/lib/ipc/core.gen.ts");
    let tmp = tempfile::tempdir().unwrap();
    let fresh = tmp.path().join("core.gen.ts");
    launcher_911_lib::ipc::export_bindings(&fresh).unwrap();
    let fresh_text = std::fs::read_to_string(&fresh).unwrap().replace("\r\n", "\n");
    if std::env::var_os("L911_WRITE_BINDINGS").is_some() {
        std::fs::create_dir_all(committed.parent().unwrap()).unwrap();
        std::fs::write(&committed, &fresh_text).unwrap();
        return;
    }
    let old = std::fs::read_to_string(&committed).unwrap_or_default().replace("\r\n", "\n");
    assert!(
        old == fresh_text,
        "ui/src/lib/ipc/core.gen.ts is stale: run `L911_WRITE_BINDINGS=1 cargo test -p launcher-911 core_bindings`"
    );
}

#[test]
fn bus_events_are_forwarded_to_the_ui() {
    use l911_core::events::{PreflightStepEvent, StepStatus};
    use l911_core::CoreEvent;
    use tauri::Listener;
    let dir = tempfile::tempdir().unwrap();
    let mut app = build_app(dir.path(), Arc::new(AtomicBool::new(false)));
    // The app's own `setup` (which starts the forwarder) runs on the first event-loop iteration,
    // after every plugin's `setup` already ran during `build()`; it also creates the `main` window.
    #[allow(deprecated)]
    app.run_iteration(|_, _| {});
    let (tx, rx) = std::sync::mpsc::channel::<(String, serde_json::Value)>();
    for name in [l911_core::events::UI_EVENT, l911_core::events::UI_PREFLIGHT_EVENT] {
        let tx = tx.clone();
        app.listen_any(name, move |e| {
            let _ = tx.send((name.to_string(), serde_json::from_str(e.payload()).unwrap()));
        });
    }
    let step = PreflightStepEvent { session_id: "s1".into(), step: "core.launch".into(), status: StepStatus::Ok, detail: None };
    app.core().events.publish(CoreEvent::PreflightStep(step));
    let mut got = std::collections::HashMap::new();
    while got.len() < 2 {
        let (name, payload) = rx.recv_timeout(std::time::Duration::from_secs(5)).expect("event forwarded");
        got.insert(name, payload);
    }
    assert_eq!(got["l911://event"]["type"], "PreflightStep");
    assert_eq!(got["l911://event"]["data"]["step"], "core.launch");
    assert_eq!(got["preflight://step"]["status"], "ok");
}

/// The exact pattern crates/l911-core/README.md tells section plugins to use.
mod section_pattern {
    use l911_core::{CoreExt, IpcResult};
    use tauri::plugin::{Builder, TauriPlugin};
    use tauri::{Runtime, State};

    #[derive(serde::Serialize, specta::Type)]
    pub struct Thing {
        pub name: String,
        pub at: i64,
    }

    #[tauri::command]
    fn ping() -> &'static str {
        "demo ok"
    }

    #[tauri::command]
    fn things(core: State<'_, l911_core::CoreState>) -> IpcResult<Vec<Thing>> {
        core.ensure_can_write()?;
        Ok(vec![Thing { name: "x".into(), at: l911_core::now_ms() }])
    }

    pub fn ipc<R: Runtime>() -> tauri_specta::Builder<R> {
        tauri_specta::Builder::<R>::new()
            .plugin_name("l911-demo")
            .commands(tauri_specta::collect_commands![ping, things])
            .disable_serde_phases()
            .dangerously_cast_bigints_to_number()
    }

    pub fn init<R: Runtime>() -> TauriPlugin<R> {
        let ipc = ipc::<R>();
        Builder::new("l911-demo")
            .invoke_handler(ipc.invoke_handler())
            .setup(|app, _api| {
                let _core = app.core();
                Ok(())
            })
            .build()
    }
}

#[test]
fn section_pattern_generates_plugin_bindings() {
    let _ = section_pattern::init::<MockRuntime>();
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("ipc.gen.ts");
    section_pattern::ipc::<tauri::Wry>()
        .export(specta_typescript::Typescript::default(), &out)
        .unwrap();
    let ts = std::fs::read_to_string(out).unwrap();
    assert!(ts.contains("\"plugin:l911-demo|ping\""), "{ts}");
    assert!(ts.contains("\"plugin:l911-demo|things\""));
    assert!(ts.contains("export type Thing"));
}
