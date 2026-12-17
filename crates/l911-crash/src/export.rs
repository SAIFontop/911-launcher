//! Export a crash as a zip: `report.md`, `log-tail.txt`, `dump-summary.json`.
//! The minidump itself holds raw process memory and is only added when `include_dump` is set
//! (the UI asks for explicit confirmation with a warning first).

use std::fmt::Write as _;
use std::io::Write;
use std::path::{Path, PathBuf};

use zip::write::SimpleFileOptions;

use crate::model::CrashReport;

pub fn markdown(r: &CrashReport) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "# Crash report `{}`\n", r.short_signature);
    let _ = writeln!(s, "- **When (UTC ms):** {}", r.at as i64);
    let _ = writeln!(s, "- **Signature:** `{}`", r.signature);
    let _ = writeln!(s, "- **Confidence:** {}", r.confidence.as_str());
    let _ = writeln!(s, "- **Summary:** {}", r.summary);
    if let Some(n) = &r.fivem.name {
        let _ = writeln!(s, "- **FiveM crash name (computed):** {n}{}", r.fivem.signature.as_ref().map(|x| format!(" (`{x}`)")).unwrap_or_default());
    }
    if let Some(b) = r.fivem.build {
        let _ = writeln!(s, "- **Game build:** {b}");
    }
    if let Some(n) = r.context.server_name.as_ref().or(r.context.server_key.as_ref()) {
        let _ = writeln!(s, "- **Server:** {n}");
    }
    if let Some(p) = &r.primary {
        let _ = writeln!(s, "\n## Cause: {}\n\n{}\n", p.en.title, p.en.cause);
        let _ = writeln!(s, "Rule `{}`, fixes: {}\n", p.kb_id, if p.fix_ids.is_empty() { "-".into() } else { p.fix_ids.join(", ") });
        let _ = writeln!(s, "### Evidence");
        for e in &p.evidence {
            let _ = writeln!(s, "- {}: `{}`", e.kind, e.detail.replace('`', "'"));
        }
    } else {
        let _ = writeln!(s, "\n## Cause: unknown\n\nNo knowledge-base rule matched; the raw evidence follows.");
    }
    if let Some(known) = &r.fivem.known_explanation {
        let _ = writeln!(s, "\n### FiveM's note\n\n{known}");
    }
    for m in &r.also {
        let _ = writeln!(s, "\n_Also matched:_ {} ({})", m.en.title, m.confidence.as_str());
    }
    if let Some(d) = &r.dump {
        let _ = writeln!(s, "\n## Exception\n");
        let _ = writeln!(s, "- {} ({}) at `{}`", d.exception_name, d.exception_code, d.exception_address);
        if let (Some(m), Some(o)) = (&d.module, &d.offset) {
            let _ = writeln!(s, "- Module: `{m}+{o}`");
        }
        if let (Some(k), Some(a)) = (&d.access, &d.access_address) {
            let _ = writeln!(s, "- Memory access: {k} `{a}`");
        }
        let _ = writeln!(s, "\n### Crashing thread (module + offset, no symbols)\n");
        for f in &d.stack {
            let _ = writeln!(s, "- `{}+{}` ({})", f.module.as_deref().unwrap_or("?"), f.offset, f.trust);
        }
        let flagged: Vec<_> = d.modules.iter().filter(|m| m.flag.is_some()).collect();
        if !flagged.is_empty() {
            let _ = writeln!(s, "\n### Flagged modules\n");
            for m in flagged {
                let _ = writeln!(s, "- `{}` {} — {}", m.name, m.version.as_deref().unwrap_or(""), m.flag.as_deref().unwrap_or(""));
            }
        }
    } else if let Some(e) = &r.dump_error {
        let _ = writeln!(s, "\n## Dump\n\n{e}");
    }
    let m = &r.memory;
    let _ = writeln!(s, "\n## Memory\n");
    let opt = |v: Option<u32>| v.map(|v| v.to_string()).unwrap_or_else(|| "?".into());
    let _ = writeln!(s, "- RAM: {} MB free of {} MB ({}% used)", opt(m.ram_available_mb), opt(m.ram_total_mb), opt(m.memory_load_pct));
    let _ = writeln!(s, "- Commit: {} / {} MB", opt(m.commit_used_mb), opt(m.commit_limit_mb));
    let _ = writeln!(s, "- Game process: private {} MB, working set {} MB", opt(m.process_private_mb), opt(m.process_working_set_mb));
    if m.vram_mb.is_some() {
        let _ = writeln!(s, "- VRAM in use (last sample): {} MB", opt(m.vram_mb));
    }
    if !r.events.is_empty() {
        let _ = writeln!(s, "\n## Windows events (±2 min)\n");
        for e in &r.events {
            let _ = writeln!(s, "- {} {} ({}): {}", e.log, e.id, e.provider, e.summary);
        }
    }
    if !r.patterns.is_empty() {
        let _ = writeln!(s, "\n## Patterns\n");
        for p in &r.patterns {
            let _ = writeln!(
                s,
                "- {:?} `{}`: {} crashes / {} sessions with it, {} / {} without",
                p.factor,
                p.label.as_deref().unwrap_or(&p.value),
                p.crashes_with,
                p.sessions_with,
                p.crashes_without,
                p.sessions_without
            );
        }
    }
    let _ = writeln!(s, "\nLog tail: `log-tail.txt` ({} lines{}).", r.log_tail.len(), r.log_file.as_ref().map(|f| format!(", from {f}")).unwrap_or_default());
    s
}

/// Write the zip into `out_dir`; returns its path.
pub fn export(r: &CrashReport, dump_path: &Path, include_dump: bool, out_dir: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(out_dir)?;
    let path = out_dir.join(format!("crash-{}-{}.zip", r.short_signature, &r.id.chars().take(8).collect::<String>()));
    let tmp = path.with_extension("zip.part");
    {
        let f = std::fs::File::create(&tmp)?;
        let mut z = zip::ZipWriter::new(f);
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        z.start_file("report.md", opts)?;
        z.write_all(markdown(r).as_bytes())?;
        z.start_file("log-tail.txt", opts)?;
        z.write_all(r.log_tail.join("\n").as_bytes())?;
        z.start_file("dump-summary.json", opts)?;
        let summary = serde_json::json!({
            "signature": r.signature,
            "confidence": r.confidence,
            "dump": r.dump,
            "memory": r.memory,
            "fivem": r.fivem,
            "events": r.events,
            "primary": r.primary,
            "also": r.also,
        });
        z.write_all(serde_json::to_string_pretty(&summary).unwrap_or_default().as_bytes())?;
        if include_dump {
            z.start_file(r.dump_file.clone(), opts.large_file(true))?;
            let mut f = std::fs::File::open(dump_path)?;
            std::io::copy(&mut f, &mut z)?;
        }
        z.finish().map_err(std::io::Error::other)?;
    }
    std::fs::rename(&tmp, &path)?;
    Ok(path)
}
