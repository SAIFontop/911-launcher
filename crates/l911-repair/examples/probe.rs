//! Read-only: prints what the system checks see on this machine, and the real cache layout.
//! `cargo run -p l911-repair --example probe`
use l911_repair::probe::{RealProbe, SystemProbe};

fn main() {
    let p = RealProbe;
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let app = std::path::Path::new(&local).join("FiveM").join("FiveM.app");
    println!("disk free: {:?} GB", p.disk_free(&app).map(|b| b >> 30));
    println!("memory: {:?}", p.memory().map(|m| (m.total_ram >> 20, m.pagefile >> 20, m.pagefile_system_managed, m.pagefile_disabled)));
    for g in p.gpu_drivers() {
        println!("gpu: {g:?} vendor={} discrete={}", g.vendor(), g.is_discrete());
    }
    println!("vcredist: {:?}", p.vcredist_x64());
    println!("dotnet: {:?}", p.dotnet_runtimes());
    println!("gta candidates: {:?}", p.gta_install_candidates());
    let rules = l911_repair::rules::ConflictRules::bundled();
    let procs = p.process_names();
    println!("processes: {} running; conflicting: {:?}", procs.len(), rules.matches(&procs).iter().map(|e| &e.id).collect::<Vec<_>>());
    let t = std::time::Instant::now();
    let light = l911_repair::cache::info(&app.join("data"), true);
    println!("cache light: {} MB in {:?}", light.light_bytes >> 20, t.elapsed());
    let t = std::time::Instant::now();
    let full = l911_repair::cache::info(&app.join("data"), false);
    println!("cache full: {} MB, protected {} MB in {:?}", full.full_bytes >> 20, full.protected_bytes >> 20, t.elapsed());
    for f in &full.folders {
        println!("  {:<24} {:?} {:>8} MB {:>6} files", f.name, f.level, f.bytes >> 20, f.files);
    }
    let h = l911_repair::cache::health(&app.join("data"), std::time::SystemTime::now());
    println!("cache health: {:?}", h);
    if let Ok(m) = l911_repair::integrity::load(&app) {
        let t = std::time::Instant::now();
        let q = l911_repair::integrity::verify(&app, &m, false);
        println!("integrity quick: {} checked, {} bad, extras {:?} in {:?}", q.checked, q.bad.len(), q.extras, t.elapsed());
        let t = std::time::Instant::now();
        let d = l911_repair::integrity::verify(&app, &m, true);
        println!("integrity deep: {} bad in {:?}", d.bad.len(), t.elapsed());
    }
}
