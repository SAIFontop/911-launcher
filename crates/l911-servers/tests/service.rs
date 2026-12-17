//! The servers service through a real `Core` on temp dirs, fed with the anonymised fixtures.
//! No network: the API base points at a closed local port and every server address is TEST-NET.

use l911_core::events::EndpointKind;
use l911_core::game::{ProcInfo, ProcessSource};
use l911_core::helper::HelperLaunch;
use l911_core::launch::{JoinTarget, Launcher};
use l911_core::paths::{AppDirs, PathRoots};
use l911_core::{Core, CoreConfig, CoreEvent, PreflightCtx, PreflightStep, StepOutcome};
use l911_servers::logs::ConnEvent;
use l911_servers::model::{ConnectionSource, EndpointSource, ListFilters, PageReq, SortKey};
use l911_servers::service::{ServerStatusStep, Servers, EV_CONNECTION, EV_UPDATED};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const STREAM: &[u8] = include_bytes!("fixtures/stream_sample.bin");
/// Nothing listens here: API calls fail fast instead of reaching the internet.
const DEAD_API: &str = "http://127.0.0.1:9/api/servers/";

struct NoLaunch;
impl Launcher for NoLaunch {
    fn spawn(&self, _exe: &Path, _args: &[String]) -> l911_core::Result<u32> {
        Ok(1)
    }
}
struct NoProcs;
impl ProcessSource for NoProcs {
    fn snapshot(&mut self) -> Vec<ProcInfo> {
        vec![]
    }
}

type Events = Arc<Mutex<Vec<(String, Value)>>>;

struct Env {
    _dir: tempfile::TempDir,
    core: Arc<Core>,
    servers: Arc<Servers>,
    ui: Events,
}

fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::new(CoreConfig {
        dirs: AppDirs::new(dir.path().join("911Launcher")),
        path_roots: Some(PathRoots { local_appdata: dir.path().join("Local"), appdata: dir.path().join("Roaming") }),
        launcher: Arc::new(NoLaunch),
        process_source: Arc::new(|| Box::new(NoProcs)),
        helper_exe: PathBuf::from("none"),
        helper_launch: HelperLaunch::Unelevated,
    })
    .unwrap();
    // The last stream body, as `refresh_list` caches it.
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    std::io::Write::write_all(&mut gz, STREAM).unwrap();
    std::fs::create_dir_all(&core.dirs.cache).unwrap();
    std::fs::write(core.dirs.cache.join("servers.bin"), gz.finish().unwrap()).unwrap();

    let ui: Events = Arc::default();
    let sink = ui.clone();
    let servers = Servers::new(core.clone(), DEAD_API, Arc::new(move |ev, v| sink.lock().unwrap().push((ev.to_string(), v)))).unwrap();
    assert!(servers.load_cache().is_some(), "cache fixture loads");
    Env { _dir: dir, core, servers, ui }
}

fn all(s: &Servers) -> Vec<l911_servers::model::ServerRow> {
    s.list("", &ListFilters::default(), SortKey::Players, PageReq { offset: 0, limit: 500 }).rows
}

#[test]
fn cached_list_is_searchable_and_classified() {
    let e = env();
    let rows = all(&e.servers);
    assert_eq!(rows.len(), 32, "gta5 servers of the fixture");
    assert!(e.ui.lock().unwrap().iter().any(|(ev, v)| ev == EV_UPDATED && v["source"] == "cache"));
    assert!(rows.windows(2).all(|w| w[0].clients >= w[1].clients));
    // classification from what the API announced
    let kinds: Vec<_> = rows.iter().filter_map(|r| r.endpoint_kind).collect();
    assert!(kinds.contains(&EndpointKind::Direct));
    assert!(kinds.contains(&EndpointKind::Relay));
    assert!(kinds.contains(&EndpointKind::CdnProxy));
    // search by colour-coded name (codes stripped) and by code
    let r = e.servers.list("sample server", &ListFilters::default(), SortKey::Relevance, PageReq::default());
    assert!(r.total > 0);
    let key = rows[0].key.clone();
    let r = e.servers.list(&key, &ListFilters::default(), SortKey::Relevance, PageReq::default());
    assert_eq!(r.rows[0].key, key);
    let st = e.servers.status();
    assert_eq!(st.count, 32);
    assert!(st.list_at.is_some());
    let f = e.servers.facets();
    assert_eq!(f.total, 32);
}

#[test]
fn join_target_never_reveals_a_hidden_address() {
    let e = env();
    let rows = all(&e.servers);
    let direct = rows.iter().find(|r| r.endpoint_kind == Some(EndpointKind::Direct)).unwrap();
    let t = e.servers.join_target(&direct.key).unwrap();
    assert!(t.ends_with(":30120") || t.contains(':'), "direct server joins by its announced ip:port: {t}");
    for r in rows.iter().filter(|r| matches!(r.endpoint_kind, Some(EndpointKind::Relay | EndpointKind::CdnProxy))) {
        assert_eq!(e.servers.join_target(&r.key).unwrap(), format!("cfx.re/join/{}", r.key));
        let v = e.servers.summaries(std::slice::from_ref(&r.key)).unwrap().remove(0);
        let ep = v.server.endpoint.unwrap();
        assert_eq!(ep.source, EndpointSource::Api);
        assert!(!ep.address.chars().next().unwrap().is_ascii_digit(), "relay/proxy shows only the announced URL: {}", ep.address);
    }
    assert_eq!(e.servers.join_target("nosuch").unwrap_err().code, "servers.unknown_server");
}

#[tokio::test(flavor = "multi_thread")]
async fn favorites_persist_and_reorder() {
    let e = env();
    let rows = all(&e.servers);
    let (a, b) = (rows[0].key.clone(), rows[1].key.clone());
    e.servers.favorite_add(&a).await.unwrap();
    let favs = e.servers.favorite_add(&b).await.unwrap();
    assert_eq!(favs.iter().map(|f| f.server_key.as_str()).collect::<Vec<_>>(), [a.as_str(), b.as_str()]);
    let favs = e.servers.favorite_reorder(&[b.clone(), a.clone()]).unwrap();
    assert_eq!(favs[0].server_key, b);
    let favs = e.servers.favorite_set_profile(&a, Some("ranked")).unwrap();
    assert_eq!(favs.iter().find(|f| f.server_key == a).unwrap().profile_id.as_deref(), Some("ranked"));
    let only = e.servers.list("", &ListFilters { favorites_only: true, ..Default::default() }, SortKey::Players, PageReq::default());
    assert_eq!(only.total, 2);
    assert!(only.rows.iter().all(|r| r.favorite));
    // a second service on the same DB sees them (persisted)
    let again = Servers::new(e.core.clone(), DEAD_API, Arc::new(|_, _| {})).unwrap();
    assert_eq!(again.favorites().unwrap().len(), 2);
    let favs = e.servers.favorite_remove(&b).unwrap();
    assert_eq!(favs.len(), 1);
    assert_eq!(favs[0].position, 0);
}

#[test]
fn log_events_publish_connected_and_disconnected() {
    let e = env();
    let mut bus = e.core.events.subscribe();
    let rows = all(&e.servers);
    let direct = rows.iter().find(|r| r.endpoint_kind == Some(EndpointKind::Direct)).unwrap();
    let addr = e.servers.summaries(std::slice::from_ref(&direct.key)).unwrap().remove(0).server.endpoint.unwrap().address;

    e.servers.on_conn_event(ConnEvent::Connected { target: Some(addr.clone()), build: Some(3095), onesync: Some(true) });
    match bus.try_recv().unwrap() {
        CoreEvent::ServerConnected { endpoint, endpoint_kind, server_key, build, .. } => {
            assert_eq!(endpoint, addr);
            assert_eq!(endpoint_kind, EndpointKind::Direct);
            assert_eq!(server_key.as_deref(), Some(direct.key.as_str()));
            assert_eq!(build, Some(3095));
        }
        other => panic!("unexpected {other:?}"),
    }
    let c = e.servers.connection().unwrap();
    assert_eq!(c.server_key.as_deref(), Some(direct.key.as_str()));
    // the address this client used is remembered (source "log")
    let v = e.servers.view(e.servers.current(&direct.key).unwrap()).unwrap();
    assert!(v.known_endpoints.iter().any(|k| k.endpoint == addr && k.source == "log"));

    e.servers.on_conn_event(ConnEvent::Disconnected { target: None, reason: Some("game_exited".into()) });
    match bus.try_recv().unwrap() {
        CoreEvent::ServerDisconnected { endpoint, reason, .. } => {
            assert_eq!(endpoint, addr);
            assert_eq!(reason.as_deref(), Some("game_exited"));
        }
        other => panic!("unexpected {other:?}"),
    }
    assert!(e.servers.connection().is_none());
    let ui = e.ui.lock().unwrap();
    assert_eq!(ui.iter().filter(|(ev, _)| ev == EV_CONNECTION).count(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn preflight_step_falls_back_to_saved_data_when_offline() {
    let e = env();
    let rows = all(&e.servers);
    let relay = rows.iter().find(|r| r.endpoint_kind == Some(EndpointKind::Relay)).unwrap();
    let step = ServerStatusStep(Arc::downgrade(&e.servers));
    let target = JoinTarget::parse(&format!("cfx.re/join/{}", relay.key)).unwrap();
    let ctx = PreflightCtx::new(e.core.clone(), Some(target), false);
    let out = step.run(&ctx).await.unwrap();
    match out {
        StepOutcome::Warning(w) => assert!(w.starts_with("saved_data;players:"), "{w}"),
        other => panic!("expected saved-data warning, got {other:?}"),
    }
    let hint = ctx.server();
    assert_eq!(hint.server_key.as_deref(), Some(relay.key.as_str()));
    assert!(hint.server_name.is_some());

    // unknown target: skipped, the endpoint still goes to later steps
    let ctx = PreflightCtx::new(e.core.clone(), Some(JoinTarget::parse("198.51.100.77:30120").unwrap()), false);
    assert!(matches!(step.run(&ctx).await.unwrap(), StepOutcome::Skipped(s) if s == "unknown_server"));
    assert_eq!(ctx.server().endpoint.as_deref(), Some("198.51.100.77:30120"));
}

#[test]
fn hidden_player_lists_are_reported_as_hidden() {
    use l911_servers::service::players_from;
    use serde_json::json;
    let real: Vec<Value> = serde_json::from_str(include_str!("fixtures/players_sample.json")).unwrap();
    let list = players_from(&real, real.len() as u32).unwrap();
    assert_eq!(list.len(), real.len());
    assert!(list.windows(2).all(|w| w[0].id <= w[1].id));
    let placeholders = vec![json!({"id": 0, "name": "Player", "ping": 0}); 5];
    assert!(players_from(&placeholders, 1900).is_none());
    assert!(players_from(&[], 12).is_none());
    assert_eq!(players_from(&[], 0).unwrap().len(), 0);
}

/// Connection history (stats #3) + live ping (stats #1): a connection becomes a `connections` row,
/// the ping loop measures the connected endpoint and hands it to `core.ping` (perf puts it on
/// `PerfSample`), and old CitizenFX logs are imported once without doubling the live row.
#[tokio::test(flavor = "multi_thread")]
async fn connection_history_live_ping_and_log_import() {
    let e = env();
    // A local listener stands in for the game server (no network).
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let _ = listener.accept().await;
        }
    });
    let addr = format!("127.0.0.1:{port}");
    let before = l911_core::now_ms();
    e.servers.on_conn_event(ConnEvent::Connected { target: Some(addr.clone()), build: Some(3258), onesync: Some(true) });

    let ms = e.servers.live_ping_once(true).await;
    assert!(ms.is_some_and(|m| m < 1000), "{ms:?}");
    assert_eq!(e.core.ping.get(l911_core::now_ms()), ms, "perf reads this for PerfSample.ping_ms");
    assert_eq!(e.servers.connection().unwrap().ping_ms, ms);

    let rows = e.servers.connections(0, i64::MAX).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].endpoint.as_deref(), rows[0].disconnected_at, rows[0].source), (Some(addr.as_str()), None, ConnectionSource::Live));
    assert!(rows[0].connected_at >= before);

    // The same connection announced again (launcher restart) keeps its row.
    e.servers.on_conn_event(ConnEvent::Connected { target: Some(addr.clone()), build: Some(3258), onesync: Some(true) });
    assert_eq!(e.servers.connections(0, i64::MAX).unwrap().len(), 1);

    e.servers.on_conn_event(ConnEvent::Disconnected { target: None, reason: Some("game_exited".into()) });
    assert_eq!(e.core.ping.get(l911_core::now_ms()), None, "no ping once disconnected");
    assert_eq!(e.servers.live_ping_once(true).await, None);
    let rows = e.servers.connections(0, i64::MAX).unwrap();
    assert_eq!(rows[0].reason.as_deref(), Some("game_exited"));
    assert!(rows[0].disconnected_at.is_some());

    // Two finished logs from 2026-12-15 (UTC names): imported once; the window filter applies.
    let logs = tempfile::tempdir().unwrap();
    let fixture = include_str!("fixtures/citizenfx_connect.log");
    std::fs::write(logs.path().join("CitizenFX_log_2026-12-15T140439.log"), fixture).unwrap();
    std::fs::write(logs.path().join("CitizenFX_log_2026-12-15T143228.log"), include_str!("fixtures/citizenfx_rejected.log")).unwrap();
    let rep = e.servers.import_logs(logs.path()).unwrap();
    assert_eq!((rep.files, rep.added, rep.skipped), (2, 1, 0));
    let again = e.servers.import_logs(logs.path()).unwrap();
    assert_eq!((again.files, again.added), (0, 0), "files are imported once");
    let day = e.servers.connections(1_797_343_479_000, 1_797_343_479_000 + 3_600_000).unwrap();
    assert_eq!(day.len(), 1);
    assert_eq!(day[0].connected_at, 1_797_343_479_000 + 28_547);
    assert_eq!((day[0].source, day[0].endpoint.as_deref(), day[0].build), (ConnectionSource::Log, Some("203.0.113.10:30120"), Some(3095)));
}
