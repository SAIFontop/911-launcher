//! End-to-end flows of the files section on a real `Core` built over temp dirs.
//! Never touches the real FiveM / GTA folders.

use l911_core::events::{CoreEvent, FileChangeKind, ModChangeKind};
use l911_core::game::{ProcInfo, ProcessSource};
use l911_core::helper::HelperLaunch;
use l911_core::launch::Launcher;
use l911_core::paths::{AppDirs, PathRoots};
use l911_core::{Core, CoreConfig, ErrorPayload};
use l911_files::error::FilesError;
use l911_files::index::FileState;
use l911_files::service::FilesService;
use l911_files::visual::{VisualChange, VisualKind};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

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

const SETTINGS: &str = include_str!("data/gta5_settings.xml");

struct Env {
    _dir: tempfile::TempDir,
    core: Arc<Core>,
    svc: Arc<FilesService>,
    app: PathBuf,
    cfx: PathBuf,
    gta: PathBuf,
}

fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let local = dir.path().join("Local");
    let app = local.join("FiveM").join("FiveM.app");
    let cfx = dir.path().join("Roaming").join("CitizenFX");
    let gta = dir.path().join("GTA");
    for d in [app.join("citizen").join("common").join("data"), app.join("mods"), app.join("data").join("cache"), cfx.clone(), gta.join("update")] {
        fs::create_dir_all(d).unwrap();
    }
    fs::write(local.join("FiveM").join("FiveM.exe"), b"exe").unwrap();
    fs::write(app.join("adhesive.dll"), b"MZ adhesive").unwrap();
    fs::write(app.join("citizen").join("version.txt"), b"1268100116").unwrap();
    fs::write(app.join("citizen").join("common").join("data").join("gameconfig.xml"), b"<a>\r\n  <b/>\r\n</a>\r\n").unwrap();
    fs::write(app.join("CitizenFX.ini"), format!("[Game]\r\nIVPath={}\r\nUpdateChannel=beta\r\n", gta.display())).unwrap();
    fs::write(gta.join("GTA5.exe"), b"exe").unwrap();
    fs::write(gta.join("x64a.rpf"), b"7FPR").unwrap();
    fs::write(cfx.join("gta5_settings.xml"), SETTINGS).unwrap();
    fs::write(cfx.join("fivem.cfg"), b"unbindall\r\nseta \"cl_drawFPS\" \"false\"\r\n").unwrap();
    let core = Core::new(CoreConfig {
        dirs: AppDirs::new(dir.path().join("911Launcher")),
        path_roots: Some(PathRoots { local_appdata: local, appdata: dir.path().join("Roaming") }),
        launcher: Arc::new(NoLaunch),
        process_source: Arc::new(|| Box::new(NoProcs)),
        helper_exe: PathBuf::from("none"),
        helper_launch: HelperLaunch::Unelevated,
    })
    .unwrap();
    core.rediscover_paths().unwrap();
    let svc = FilesService::new(core.clone()).unwrap();
    Env { _dir: dir, core, svc, app, cfx, gta }
}

fn fivem_running(core: &Core) {
    let mut src = NoProcs;
    core.game.observe(&[ProcInfo { pid: 77, name: "FiveM.exe".into(), start_time: 0, exe: None }], &mut src);
}

fn code(e: FilesError) -> String {
    ErrorPayload::from(e).code
}

#[test]
fn save_then_restore_gives_back_the_same_hash() {
    let e = env();
    let p = e.app.join("citizen").join("common").join("data").join("gameconfig.xml");
    let original = fs::read(&p).unwrap();
    let doc = e.svc.read(&p).unwrap();
    assert!(doc.writable);
    assert_eq!(doc.report.errors, 0);

    let edited = doc.text.replace("<b/>", "<b value=\"1\"/>");
    let w = e.svc.write(&p, &edited, false, Some(&doc.hash)).unwrap();
    let backup = w.backup_id.clone().expect("a backup was taken");
    assert_eq!(fs::read_to_string(&p).unwrap(), edited);
    assert_eq!(w.hash, blake3::hash(edited.as_bytes()).to_hex().to_string());

    // Diff shows both sides.
    let d = e.svc.diff(&backup, &p).unwrap();
    assert_eq!(d.before.as_deref(), Some(std::str::from_utf8(&original).unwrap()));
    assert_eq!(d.after.as_deref(), Some(edited.as_str()));

    // The backup is listed for this path.
    assert!(e.svc.backups(Some(&p)).unwrap().iter().any(|b| b.id == backup));

    let r = e.svc.restore(&backup, Some(vec![p.clone()])).unwrap();
    assert_eq!(r.written, 1);
    assert_eq!(fs::read(&p).unwrap(), original);
    assert_eq!(blake3::hash(&fs::read(&p).unwrap()).to_hex().to_string(), d.before_hash.unwrap());
}

#[test]
fn identical_content_writes_nothing() {
    let e = env();
    let p = e.app.join("citizen").join("version.txt");
    let w = e.svc.write(&p, "1268100116", false, None).unwrap();
    assert!(w.backup_id.is_none());
    assert!(e.svc.backups(Some(&p)).unwrap().is_empty());
}

#[test]
fn invalid_xml_is_refused_unless_forced_and_reports_line() {
    let e = env();
    let p = e.app.join("citizen").join("common").join("data").join("gameconfig.xml");
    let bad = "<a>\r\n  <b>\r\n</a>\r\n";
    let rep = e.svc.validate(&p, bad).unwrap();
    assert_eq!(rep.errors, 1);
    assert_eq!(rep.issues[0].line, 3, "{:?}", rep.issues);
    assert_eq!(code(e.svc.write(&p, bad, false, None).unwrap_err()), "files.invalid");
    assert_ne!(fs::read_to_string(&p).unwrap(), bad);
    let w = e.svc.write(&p, bad, true, None).unwrap();
    assert!(w.backup_id.is_some());
    assert_eq!(fs::read_to_string(&p).unwrap(), bad);
}

#[test]
fn writes_refused_while_fivem_runs_and_never_in_gta_or_caches() {
    let e = env();
    let p = e.cfx.join("fivem.cfg");
    assert_eq!(code(e.svc.write(&e.gta.join("update").join("x.meta"), "<a/>", false, None).unwrap_err()), "files.read_only");
    assert_eq!(code(e.svc.write(&e.app.join("data").join("cache").join("x.txt"), "x", false, None).unwrap_err()), "files.read_only");
    assert_eq!(code(e.svc.write(Path::new("C:\\Windows\\x.ini"), "x", false, None).unwrap_err()), "files.outside_roots");
    fivem_running(&e.core);
    let before = fs::read(&p).unwrap();
    assert_eq!(code(e.svc.write(&p, "unbindall\r\n", false, None).unwrap_err()), "core.game_running");
    assert_eq!(fs::read(&p).unwrap(), before);
    assert!(e.svc.backups(None).unwrap().is_empty(), "nothing captured when refused");
}

#[test]
fn stale_base_hash_is_a_conflict() {
    let e = env();
    let p = e.cfx.join("fivem.cfg");
    let doc = e.svc.read(&p).unwrap();
    fs::write(&p, b"unbindall\r\n").unwrap();
    assert_eq!(code(e.svc.write(&p, &doc.text, false, Some(&doc.hash)).unwrap_err()), "files.conflict");
}

#[test]
fn visual_edit_changes_only_the_value() {
    let e = env();
    let doc = e.svc.visual_get(VisualKind::Gta5Settings).unwrap();
    assert!(doc.exists && doc.writable);
    assert!(doc.entries.iter().any(|x| x.key == "graphics/LodScale" && x.value == "0.800000"));
    let out = e
        .svc
        .visual_set(VisualKind::Gta5Settings, &[VisualChange { key: "graphics/LodScale".into(), value: "0.5".into() }], doc.hash.as_deref())
        .unwrap();
    assert!(out.backup_id.is_some());
    let after = fs::read_to_string(e.cfx.join("gta5_settings.xml")).unwrap();
    assert_eq!(after, SETTINGS.replace("<LodScale value=\"0.800000\"", "<LodScale value=\"0.500000\""));
    // Out-of-schema value refused, file untouched.
    let bad = e.svc.visual_set(VisualKind::Gta5Settings, &[VisualChange { key: "graphics/TextureQuality".into(), value: "9".into() }], None);
    assert_eq!(code(bad.unwrap_err()), "files.visual");
    assert_eq!(fs::read_to_string(e.cfx.join("gta5_settings.xml")).unwrap(), after);

    let cfg = e.svc.visual_set(VisualKind::FivemCfg, &[VisualChange { key: "convar:cl_drawFPS".into(), value: "true".into() }], None).unwrap();
    assert!(cfg.entries.iter().any(|x| x.key == "convar:cl_drawFPS" && x.value == "true"));
    assert_eq!(fs::read_to_string(e.cfx.join("fivem.cfg")).unwrap(), "unbindall\r\nseta \"cl_drawFPS\" \"true\"\r\n");

    let ini = e.svc.visual_set(VisualKind::CitizenfxIni, &[VisualChange { key: "Game/UpdateChannel".into(), value: "production".into() }], None).unwrap();
    assert!(ini.entries.iter().any(|x| x.key == "Game/UpdateChannel" && x.value == "production"));

    // visualsettings does not exist yet; the GTA folder has no update.rpf here → cannot create.
    let vs = e.svc.visual_get(VisualKind::Visualsettings).unwrap();
    assert!(!vs.exists && !vs.can_create);
}

#[test]
fn tree_shows_states_ghosts_and_access() {
    let e = env();
    e.svc.baseline_create().unwrap();
    std::thread::sleep(Duration::from_millis(30));
    fs::write(e.app.join("adhesive.dll"), b"MZ ADHESIVE").unwrap();
    fs::remove_file(e.app.join("citizen").join("version.txt")).unwrap();
    fs::write(e.app.join("mods").join("x.rpf"), b"7FPR").unwrap();
    e.svc.index.scan().unwrap();

    let roots = e.svc.tree(None).unwrap();
    assert_eq!(roots.len(), 3);
    assert!(roots[0].writable && !roots[2].writable, "GTA root is read-only");
    let top = e.svc.tree(Some(&e.app)).unwrap();
    let dll = top.iter().find(|n| n.name == "adhesive.dll").unwrap();
    assert_eq!(dll.state, Some(FileState::Modified));
    let citizen = top.iter().find(|n| n.name == "citizen").unwrap();
    assert!(citizen.is_dir && citizen.changes == 1);
    assert!(top.iter().find(|n| n.name == "data").map(|n| !n.writable).unwrap());
    let cit = e.svc.tree(Some(&e.app.join("citizen"))).unwrap();
    let ghost = cit.iter().find(|n| n.name == "version.txt").unwrap();
    assert!(ghost.ghost && ghost.state == Some(FileState::Missing));
    let mods = e.svc.tree(Some(&e.app.join("mods"))).unwrap();
    assert_eq!(mods[0].state, Some(FileState::Foreign));
}

#[tokio::test]
async fn mod_backup_marks_files_managed() {
    let e = env();
    e.svc.baseline_create().unwrap();
    e.svc.start();
    let target = e.app.join("mods").join("update.rpf");
    // What the mods section does: capture the targets, then install.
    let b = e.core.backups.capture(std::slice::from_ref(&target), "install mod", "mods").unwrap();
    fs::write(&target, b"7FPR mod").unwrap();
    e.core.events.publish(CoreEvent::ModChanged { mod_id: "m1".into(), kind: ModChangeKind::Installed, backup_id: Some(b.id) });
    let mut ok = false;
    for _ in 0..50 {
        tokio::time::sleep(Duration::from_millis(40)).await;
        if e.svc.status(&target).unwrap().state == Some(FileState::Managed) {
            ok = true;
            break;
        }
    }
    assert!(ok, "file not managed: {:?}", e.svc.status(&target).unwrap());
    e.core.events.publish(CoreEvent::ModChanged { mod_id: "m1".into(), kind: ModChangeKind::Uninstalled, backup_id: None });
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(e.svc.status(&target).unwrap().state, Some(FileState::Foreign));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn watcher_debounces_and_names_the_writer() {
    let e = env();
    e.svc.baseline_create().unwrap();
    let mut rx = e.core.events.subscribe();
    assert!(e.svc.start_watcher());
    tokio::time::sleep(Duration::from_millis(300)).await;

    // An outside process writes several times quickly → one event.
    let p = e.app.join("citizen").join("version.txt");
    for i in 0..5 {
        fs::write(&p, format!("v{i}")).unwrap();
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    let ev = next_change(&mut rx, &p).await.expect("a GameFileChanged");
    assert_eq!(ev.0, FileChangeKind::Modified);
    assert_ne!(ev.1.as_deref(), Some(l911_files::watch::SELF_NAME));
    // No second event for the same burst.
    assert!(next_change(&mut rx, &p).await.is_none(), "burst was not coalesced");

    // Our own save is attributed to us.
    let cfg = e.cfx.join("fivem.cfg");
    e.svc.write(&cfg, "unbindall\r\n", false, None).unwrap();
    let ev = next_change(&mut rx, &cfg).await.expect("event for own write");
    assert_eq!(ev.1.as_deref(), Some(l911_files::watch::SELF_NAME));

    // FiveM caches are ignored.
    fs::write(e.app.join("data").join("cache").join("noise.bin"), b"x").unwrap();
    assert!(next_change(&mut rx, &e.app.join("data").join("cache").join("noise.bin")).await.is_none());

    let page = e.svc.watch_events(0);
    assert!(page.watching);
    assert_eq!(page.events.len(), 2, "{:#?}", page.events);
    assert_eq!(page.events[0].state, Some(FileState::Modified));
}

async fn next_change(rx: &mut tokio::sync::broadcast::Receiver<CoreEvent>, want: &Path) -> Option<(FileChangeKind, Option<String>)> {
    let deadline = tokio::time::Instant::now() + Duration::from_millis(2500);
    loop {
        let left = deadline.saturating_duration_since(tokio::time::Instant::now());
        match tokio::time::timeout(left, rx.recv()).await {
            Ok(Ok(CoreEvent::GameFileChanged { path, kind, by_process })) if Path::new(&path) == want => return Some((kind, by_process)),
            Ok(Ok(_)) => continue,
            _ => return None,
        }
    }
}

// ------------------------------------------------------------------ real gtaformats sidecar
// These run against `sidecars/gtaformats/dist/gtaformats.exe` (or `L911_GTAFORMATS`) and are skipped,
// with a note, when it has not been built. Every archive is self-built in a temp dir.

use l911_files::sidecar::{find_exe, RpfListing, Sidecar, SidecarConfig};

/// A visualsettings.dat built from the schema (every key at its shipped value, CRLF like the game's).
fn vs_bytes() -> Vec<u8> {
    let s = l911_files::schema::Schemas::embedded();
    let mut out = String::from("# built from schemas/visualsettings.json\r\n");
    for k in &s.vs.keys {
        out.push_str(&format!("{}\t\t{}\r\n", k.key, k.default.unwrap_or(0.0)));
    }
    out.into_bytes()
}

fn real_sidecar() -> Option<Sidecar> {
    let Some(exe) = find_exe() else {
        eprintln!("skipped: gtaformats.exe not built (sidecars/gtaformats/build.ps1)");
        return None;
    };
    Some(Sidecar::new(SidecarConfig { exe: Some(exe), idle_secs: 10, ..Default::default() }))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn real_sidecar_creates_lists_extracts_and_guards_the_gta_folder() {
    let Some(sc) = real_sidecar() else { return };
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("visualsettings.dat");
    fs::write(&src, vs_bytes()).unwrap();
    let cfg = dir.path().join("note.txt");
    fs::write(&cfg, b"hello\r\n").unwrap();
    let rpf = dir.path().join("out").join("test.rpf");
    sc.call(
        "rpf.create",
        serde_json::json!({ "out": rpf, "encryption": "open",
            "files": [ {"entry": "common/data/visualsettings.dat", "file": src}, {"entry": "x/note.txt", "file": cfg} ] }),
    )
    .await
    .unwrap();
    assert_eq!(&fs::read(&rpf).unwrap()[..4], b"7FPR");

    let l: RpfListing = sc.call_as("rpf.list", serde_json::json!({ "path": rpf })).await.unwrap();
    assert_eq!(l.encryption, "open");
    let files: Vec<_> = l.entries.iter().filter(|e| e.kind == "file").map(|e| e.path.to_lowercase()).collect();
    assert!(files.contains(&"common/data/visualsettings.dat".to_string()), "{files:?}");
    assert!(files.contains(&"x/note.txt".to_string()), "{files:?}");

    let out = dir.path().join("x").join("vs.dat");
    sc.call("rpf.extract", serde_json::json!({ "path": rpf, "entry": "common/data/visualsettings.dat", "out": out })).await.unwrap();
    assert_eq!(fs::read(&out).unwrap(), vs_bytes(), "extract is byte-identical");

    // init records the GTA folder as write-protected even when the keys cannot load (fake GTA5.exe).
    let gta = dir.path().join("GTA");
    fs::create_dir_all(&gta).unwrap();
    fs::write(gta.join("GTA5.exe"), b"not a real exe").unwrap();
    let _ = sc.call("init", serde_json::json!({ "gta_path": gta })).await;
    let err = sc
        .call("rpf.create", serde_json::json!({ "out": gta.join("evil.rpf"), "files": [ {"entry": "a.txt", "file": cfg} ] }))
        .await
        .unwrap_err();
    assert_eq!(code(err), "files.sidecar.rpf.write_refused");
    assert!(!gta.join("evil.rpf").exists());

    let err = sc.call("rpf.extract", serde_json::json!({ "path": rpf, "entry": "nope.txt", "out": out })).await.unwrap_err();
    assert_eq!(code(err), "files.sidecar.rpf.entry_not_found");
    sc.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn real_sidecar_service_flows_visual_create_and_rpf_browse() {
    let Some(builder) = real_sidecar() else { return };
    let e = env();
    // A stand-in for GTA's update\update.rpf (open encryption; the real one is NG and needs keys).
    let src = e.app.join("..").join("vs-src.dat");
    fs::write(&src, vs_bytes()).unwrap();
    let upd = e.gta.join("update").join("update.rpf");
    builder
        .call("rpf.create", serde_json::json!({ "out": upd, "files": [ {"entry": "common/data/visualsettings.dat", "file": src} ] }))
        .await
        .unwrap();
    builder.shutdown().await;
    let gta_before = fs::read(&upd).unwrap();

    // Visual editor: create citizen\common\data\visualsettings.dat from the game's copy.
    let doc = e.svc.visual_create(VisualKind::Visualsettings).await.unwrap();
    let target = e.app.join("citizen").join("common").join("data").join("visualsettings.dat");
    assert!(doc.exists && doc.writable);
    assert!(doc.backup_id.is_some(), "creation is backed up (restore = delete)");
    assert_eq!(fs::read(&target).unwrap(), vs_bytes());
    assert!(doc.entries.len() > 1000, "{}", doc.entries.len());
    assert_eq!(fs::read(&upd).unwrap(), gta_before, "GTA folder untouched");

    // RPF browser: list and read a text entry of the archive (read-only, GTA folder).
    let l = e.svc.rpf_list(&upd).await.unwrap();
    assert!(l.entries.iter().any(|x| x.path.eq_ignore_ascii_case("common/data/visualsettings.dat")));
    let t = e.svc.rpf_read_text(&upd, "common/data/visualsettings.dat").await.unwrap();
    assert_eq!(t.report.errors, 0);
    assert!(!t.writable);
    assert!(t.text.contains("Tonemapping.bright.filmic.exposure"));
}
