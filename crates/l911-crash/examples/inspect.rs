//! Local, read-only inspection of minidumps with the full analyzer. Prints to the terminal only;
//! never commit its output (real dumps contain process memory and machine details).
//! Usage: cargo run -p l911-crash --example inspect -- <FiveM.app dir> <file.dmp>...
use l911_crash::analyzer::{Analyzer, Sources};
fn main() {
    let mut args = std::env::args().skip(1);
    let app = std::path::PathBuf::from(args.next().expect("FiveM.app dir"));
    let kb = l911_crash::kb::KnowledgeBase::parse(l911_crash::BUNDLED_KB).unwrap();
    let mut sources = Sources::from_fivem_app(&app);
    sources.event_log = std::env::var_os("NO_EVENTLOG").is_none();
    let a = Analyzer::new(kb, sources);
    for p in args {
        let ctx = l911_crash::model::CrashContext { source: "history".into(), ..Default::default() };
        let r = a.analyze(std::path::Path::new(&p), ctx, &[]);
        println!("#### {} {} {:?} sig={} ({})", r.id, r.at as i64, r.confidence, r.signature, r.short_signature);
        println!("  summary: {}", r.summary);
        if let Some(p) = &r.primary {
            println!("  primary {} {:?} {:?}", p.kb_id, p.confidence, p.evidence);
        }
        for m in &r.also { println!("  also {} {:?}", m.kb_id, m.confidence); }
        println!("  fivem name={:?} known={:?} build={:?} gamelog={} packs={:?}/{:?} state={:?}", r.fivem.name, r.fivem.known_explanation.is_some(), r.fivem.build, r.fivem.has_gamelog, r.fivem.packs_used, r.fivem.packs_max, r.fivem.game_state);
        println!("  mem load={:?} commit={:?}/{:?} pf_free={:?} oom={:?}", r.memory.memory_load_pct, r.memory.commit_used_mb, r.memory.commit_limit_mb, r.memory.pagefile_free_mb, r.memory.streaming_oom);
        println!("  events={} log={:?} tail={} stack={}", r.events.len(), r.log_file, r.log_tail.len(), r.dump.as_ref().map(|d| d.stack.len()).unwrap_or(0));
        for e in &r.events { println!("    ev {} {} {}", e.id, e.provider, e.summary); }
        if let Some(d) = &r.dump { for m in d.modules.iter().filter(|m| m.flag.is_some()) { println!("    flagged {} {:?}", m.name, m.flag); } }
    }
}
