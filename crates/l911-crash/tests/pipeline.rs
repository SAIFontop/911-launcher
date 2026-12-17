//! End-to-end tests on synthetic minidumps (SYSTEM.md 2.5 tests) and, when
//! `L911_CRASH_SAMPLES` points at a folder of real dumps, on copies of those.

mod common;

use std::io::Read;
use std::sync::Arc;
use std::time::Duration;

use common::*;
use l911_core::events::{CoreEvent, EndpointKind, EventBus};
use l911_crash::analyzer::Analyzer;
use l911_crash::db::Db;
use l911_crash::model::{Confidence, CrashContext, ModuleCategory};
use l911_crash::service::{CrashService, Timing};

fn ctx() -> CrashContext {
    CrashContext { source: "history".into(), ..Default::default() }
}

#[test]
fn gpu_driver_crash_with_fivem_metadata() {
    let f = FakeFiveM::new();
    let dump = f.write_dump(
        "11111111-aaaa.dmp",
        &minidump(&SynthCrash { address: NV_BASE + 0x1_2345, params: Some([0, 0x7ff0_0000_1000]), ..Default::default() }),
    );
    f.write_gamelog(&dump, 70, false);
    f.write_log(&["loading resources", "DXGI_ERROR_DEVICE_REMOVED in Present", "last line"]);
    // FiveM's own list knows this crash by its computed name.
    let name = l911_crash::fivem::crash_words(&l911_crash::fivem::signature("nvwgf2umx.dll", 0x1_2345, Some(3258)));
    std::fs::write(f.app.join("citizen/crash-data.json"), format!(r#"{{"{name}": "A known driver crash."}}"#)).unwrap();

    let a = Analyzer::new(bundled_kb(), f.sources());
    let r = a.analyze(&dump, ctx(), &[]);
    let d = r.dump.as_ref().unwrap_or_else(|| panic!("dump parsed: {:?}", r.dump_error));
    assert_eq!(d.exception_code, "0xC0000005");
    assert_eq!(d.module.as_deref(), Some("nvwgf2umx.dll"));
    assert_eq!(d.offset.as_deref(), Some("0x12345"));
    assert_eq!(d.module_category, Some(ModuleCategory::GpuDriver));
    assert_eq!(d.access.as_deref(), Some("read"));
    // Loaded-module list and flags
    let discord = d.modules.iter().find(|m| m.name == "DiscordHook64.dll").unwrap();
    assert_eq!(discord.category, ModuleCategory::Overlay);
    assert!(discord.flag.as_deref().unwrap().contains("Discord"));
    assert_eq!(d.modules.iter().find(|m| m.name.starts_with("FiveM_b3258")).unwrap().category, ModuleCategory::Game);
    // FiveM metadata
    assert!(r.fivem.has_gamelog);
    assert_eq!(r.fivem.build, Some(3258));
    assert_eq!(r.fivem.name.as_deref(), Some(name.as_str()));
    assert_eq!(r.fivem.known_explanation.as_deref(), Some("A known driver crash."));
    assert_eq!(r.signature, "0xc0000005|nvwgf2umx.dll|0x12340|3258");
    // Log tail (crash = file mtime = now, the log lines are from an hour ago)
    assert!(r.log_file.is_some());
    assert_eq!(r.log_tail.len(), 3);
    // KB: driver module + DXGI line; no TDR event (event log off) -> gpu-tdr needs `event` -> not matched.
    let p = r.primary.as_ref().unwrap();
    assert_eq!(p.kb_id, "gpu-driver-fault");
    assert_eq!(p.confidence, Confidence::Likely);
    assert!(r.also.iter().any(|m| m.kb_id == "fivem-known"));
    assert_eq!(r.confidence, Confidence::Likely);
    // Memory from the VM counters stream + gamelog
    assert_eq!(r.memory.process_private_mb, Some(6000));
    assert_eq!(r.memory.pagefile_free_mb, Some(2000));

    // Stable signature: analysing again gives the same result.
    let r2 = a.analyze(&dump, ctx(), &[]);
    assert_eq!(r.signature, r2.signature);
    assert_eq!(r.short_signature, r2.short_signature);
}

#[test]
fn memory_exhaustion_is_likely_not_confirmed() {
    let f = FakeFiveM::new();
    // 16 GB RAM, 300 MB free, commit 97 % of the limit; null+0x48 write in the game.
    let pages = 4 * 1024 * 1024u32; // 16 GB / 4 KiB
    let dump = f.write_dump(
        "22222222-bbbb.dmp",
        &minidump(&SynthCrash { memory: Some((4096, pages, 76_800, 9_700_000, 10_000_000)), ..Default::default() }),
    );
    let r = Analyzer::new(bundled_kb(), f.sources()).analyze(&dump, ctx(), &[]);
    assert_eq!(r.memory.ram_total_mb, Some(16384));
    assert_eq!(r.memory.memory_load_pct, Some(99));
    let p = r.primary.as_ref().unwrap();
    assert_eq!(p.kb_id, "system-memory");
    assert!(p.evidence.iter().any(|e| e.kind == "memory"));
    assert!(p.evidence.iter().any(|e| e.kind == "null_pointer"));
    assert_eq!(p.confidence, Confidence::Likely, "two signs, but the rule's ceiling is likely");
    assert!(r.dump.as_ref().unwrap().module_category == Some(ModuleCategory::Game));
}

#[test]
fn fivem_error_magic_and_unknown() {
    let f = FakeFiveM::new();
    let dump = f.write_dump("33333333-cccc.dmp", &minidump(&SynthCrash { params: Some([1, 0xdeed]), ..Default::default() }));
    f.write_log(&["Error: Couldn't load resource xyz"]);
    let a = Analyzer::new(bundled_kb(), f.sources());
    let r = a.analyze(&dump, ctx(), &[]);
    let p = r.primary.as_ref().unwrap();
    assert_eq!(p.kb_id, "fivem-error-stop");
    assert_eq!(p.evidence.len(), 2);
    assert_eq!(p.confidence, Confidence::Likely);

    // No rule matches: confidence unknown and the raw evidence is the summary.
    let f2 = FakeFiveM::new();
    let dump = f2.write_dump("44444444-dddd.dmp", &minidump(&SynthCrash { params: Some([1, 0x7ff0_0000_0000]), ..Default::default() }));
    let r = Analyzer::new(bundled_kb(), f2.sources()).analyze(&dump, ctx(), &[]);
    assert!(r.primary.is_none(), "{:?}", r.primary);
    assert_eq!(r.confidence, Confidence::Unknown);
    assert!(r.summary.contains("EXCEPTION_ACCESS_VIOLATION_WRITE"), "{}", r.summary);
    assert!(r.summary.contains("FiveM_b3258_GTAProcess.exe+0x93afd7"), "{}", r.summary);
}

#[test]
fn unreadable_dump_still_gives_a_report() {
    let f = FakeFiveM::new();
    let dump = f.write_dump("55555555-eeee.dmp", b"MDMP but not really");
    let r = Analyzer::new(bundled_kb(), f.sources()).analyze(&dump, ctx(), &[]);
    assert!(r.dump.is_none());
    assert!(r.dump_error.is_some());
    assert_eq!(r.confidence, Confidence::Unknown);
}

fn service(f: &FakeFiveM, db_dir: &std::path::Path, bus: &EventBus) -> Arc<CrashService> {
    let db = Db::open(&db_dir.join("crash.db")).unwrap();
    let mut svc = CrashService::new(db, bundled_kb(), None, bus.clone(), db_dir.join("exports"), Box::new(|_| {}));
    svc.timing = Timing { stable_for: Duration::from_millis(600), gamelog_wait: Duration::from_millis(800) };
    let svc = Arc::new(svc);
    svc.set_sources(f.sources());
    svc
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn watcher_detects_a_new_dump_after_it_is_stable() {
    let f = FakeFiveM::new();
    let tmp = tempfile::tempdir().unwrap();
    let bus = EventBus::new();
    let svc = service(&f, tmp.path(), &bus);
    // An old dump present before start is picked up by the initial scan, without CrashDetected.
    f.write_dump("00000000-old.dmp", &minidump(&SynthCrash::default()));
    let mut rx = bus.subscribe();
    assert_eq!(svc.initial_scan().await, 1);
    assert_eq!(svc.initial_scan().await, 0, "no duplicate");
    tokio::spawn(svc.clone().watch());
    tokio::time::sleep(Duration::from_millis(500)).await;

    // Live context
    svc.on_event(&CoreEvent::GameStarted { pid: 7, build: Some(3258), at: l911_core::now_ms() - 60_000 });
    svc.on_event(&CoreEvent::ServerConnected {
        endpoint: "127.0.0.1:30120".into(),
        endpoint_kind: EndpointKind::Direct,
        server_key: Some("srv1".into()),
        server_name: Some("Test City".into()),
        build: Some(3258),
        pure_level: None,
        at: l911_core::now_ms() - 50_000,
    });

    // FiveM writes the dump in pieces.
    let bytes = minidump(&SynthCrash { address: DISCORD_BASE + 0x500, params: Some([0, 0x10]), ..Default::default() });
    let path = f.crashes().join("abcdef01-live.dmp");
    let (a, b) = bytes.split_at(bytes.len() / 2);
    std::fs::write(&path, a).unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let mut file = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
    std::io::Write::write_all(&mut file, b).unwrap();
    drop(file);

    let ev = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            if let Ok(CoreEvent::CrashDetected { crash_id, signature, module, confidence, .. }) = rx.recv().await {
                return (crash_id, signature, module, confidence);
            }
        }
    })
    .await
    .expect("CrashDetected within 20 s");
    assert_eq!(ev.0, "abcdef01-live");
    assert_eq!(ev.2.as_deref(), Some("DiscordHook64.dll"));
    assert!(ev.1.contains("discordhook64.dll|0x500|3258"), "{}", ev.1);
    assert_eq!(ev.3, l911_core::events::Confidence::Likely);

    let list = svc.list(None).unwrap();
    assert_eq!(list.len(), 2);
    let live = list.iter().find(|c| c.id == "abcdef01-live").unwrap();
    assert_eq!(live.server_key.as_deref(), Some("srv1"));
    assert_eq!(live.server_name.as_deref(), Some("Test City"));
    assert_eq!(live.kb_id.as_deref(), Some("overlay-hook"));
    assert!(live.title_en.is_some() && live.title_ar.is_some(), "timeline rows carry the KB title in both languages");
    let old = list.iter().find(|c| c.id == "00000000-old").unwrap();
    assert_eq!(old.server_key, None, "history crashes get no live context");

    // Reanalyse keeps the live context.
    let again = svc.reanalyze("abcdef01-live").await.unwrap();
    assert_eq!(again.context.server_key.as_deref(), Some("srv1"));

    // Export: report + log tail + dump summary, no dump unless asked.
    let stored = svc.get("abcdef01-live").unwrap().unwrap();
    let out = l911_crash::export::export(&stored.report, std::path::Path::new(&stored.dump_path), false, &svc.exports_dir).unwrap();
    let names = zip_names(&out);
    assert_eq!(names, vec!["dump-summary.json", "log-tail.txt", "report.md"]);
    let mut z = zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
    let mut md = String::new();
    z.by_name("report.md").unwrap().read_to_string(&mut md).unwrap();
    assert!(md.contains("Crash inside an overlay"));
    assert!(md.contains("DiscordHook64.dll"));
    let out = l911_crash::export::export(&stored.report, std::path::Path::new(&stored.dump_path), true, &svc.exports_dir).unwrap();
    assert!(zip_names(&out).contains(&"abcdef01-live.dmp".to_string()));
}

fn zip_names(p: &std::path::Path) -> Vec<String> {
    let z = zip::ZipArchive::new(std::fs::File::open(p).unwrap()).unwrap();
    let mut v: Vec<String> = z.file_names().map(str::to_string).collect();
    v.sort();
    v
}

#[tokio::test]
async fn initial_scan_only_takes_the_last_90_days() {
    let f = FakeFiveM::new();
    let tmp = tempfile::tempdir().unwrap();
    let svc = service(&f, tmp.path(), &EventBus::new());
    let recent = f.write_dump("recent.dmp", &minidump(&SynthCrash::default()));
    let old = f.write_dump("old.dmp", &minidump(&SynthCrash::default()));
    f.write_dump("old-full.dmp", &minidump(&SynthCrash::default()));
    let t = std::time::SystemTime::now() - Duration::from_secs(100 * 86_400);
    std::fs::File::options().write(true).open(&old).unwrap().set_modified(t).unwrap();
    let pending = svc.pending_scan(&f.crashes(), l911_core::now_ms());
    assert_eq!(pending, vec![recent]);
}

#[test]
fn patterns_from_stored_crashes_and_sessions() {
    // Mirrors patterns::tests but through the database.
    let db = Db::memory().unwrap();
    for i in 0..5 {
        db.session_start(i, Some(if i < 3 { "A" } else { "B" }), None, Some(3258), &[]).unwrap();
    }
    for i in 5..10 {
        db.session_start(i, Some("B"), None, Some(3258), &[]).unwrap();
    }
    let f = FakeFiveM::new();
    let a = Analyzer::new(bundled_kb(), f.sources());
    for i in 0..3 {
        let dump = f.write_dump(&format!("p{i}.dmp"), &minidump(&SynthCrash::default()));
        let mut c = ctx();
        c.server_key = Some("A".into());
        c.server_name = Some("Server A".into());
        let r = a.analyze(&dump, c, &[]);
        db.upsert(&l911_crash::db::StoredCrash { dump_path: dump.to_string_lossy().into(), server_key: Some("A".into()), profile_id: None, mods: vec![], report: r })
            .unwrap();
    }
    let p = l911_crash::patterns::detect(&db.crash_factors().unwrap(), &db.sessions().unwrap());
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].value, "A");
    assert_eq!(p[0].label.as_deref(), Some("Server A"));
    // A crash on A without a matching rule is now "likely" because of the pattern.
    let dump = f.write_dump("p9.dmp", &minidump(&SynthCrash { params: Some([1, 0x7ff0_0000_0000]), ..Default::default() }));
    let mut c = ctx();
    c.server_key = Some("A".into());
    let r = a.analyze(&dump, c, &p);
    assert!(r.primary.is_none());
    assert_eq!(r.confidence, Confidence::Likely);
    assert_eq!(r.patterns.len(), 1);
}

/// Real dumps from this machine (never committed): copies them to a temp dir and checks that
/// the signature is stable and the module is the one containing the exception address.
#[test]
fn real_dumps_when_provided() {
    let Some(dir) = std::env::var_os("L911_CRASH_SAMPLES") else {
        eprintln!("SKIPPED real_dumps_when_provided: set L911_CRASH_SAMPLES to a folder of real .dmp files (read-only, copied first)");
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let mut n = 0;
    let mut with_stack = 0;
    for e in std::fs::read_dir(&dir).unwrap().flatten() {
        let p = e.path();
        if !l911_crash::analyzer::is_crash_dump(&p) {
            continue;
        }
        let copy = tmp.path().join(p.file_name().unwrap());
        std::fs::copy(&p, &copy).unwrap();
        let gl = std::path::PathBuf::from(format!("{}.gamelog", p.display()));
        if gl.exists() {
            std::fs::copy(&gl, format!("{}.gamelog", copy.display())).unwrap();
        }
        let mut s = l911_crash::analyzer::Sources::from_fivem_app(tmp.path());
        s.crashes_dir = tmp.path().into();
        s.event_log = false;
        let a = Analyzer::new(bundled_kb(), s);
        let r1 = a.analyze(&copy, ctx(), &[]);
        let r2 = a.analyze(&copy, ctx(), &[]);
        assert_eq!(r1.signature, r2.signature, "{}", p.display());
        let d = r1.dump.as_ref().unwrap_or_else(|| panic!("{}: {:?}", p.display(), r1.dump_error));
        // Independent check with the minidump crate.
        let md = minidump::Minidump::read_path(&copy).unwrap();
        let exc = md.get_stream::<minidump::MinidumpException>().unwrap();
        let mods = md.get_stream::<minidump::MinidumpModuleList>().unwrap();
        let m = mods.module_at_address(exc.raw.exception_record.exception_address).unwrap();
        assert_eq!(d.module.as_deref(), Some(l911_crash::dump::file_name(&m.name).as_str()), "{}", p.display());
        assert_eq!(r1.signature.split('|').nth(1).unwrap(), l911_crash::dump::file_name(&m.name).to_lowercase());
        if !d.stack.is_empty() {
            with_stack += 1;
            assert_eq!(d.stack[0].trust, "context", "first frame comes from the thread context");
        }
        // Source untouched (copy only)
        assert_eq!(std::fs::metadata(&p).unwrap().len(), std::fs::metadata(&copy).unwrap().len());
        n += 1;
    }
    eprintln!("real_dumps_when_provided: {n} dumps checked, {with_stack} with a crashing-thread stack");
    assert!(n > 0, "no .dmp files in L911_CRASH_SAMPLES");
    assert!(with_stack > 0, "the processor walked no crashing thread");
}
