//! The analysis pipeline for one dump: steps 1–4 and 6 of SYSTEM.md 2.5 (patterns are added by
//! the service, which has the database).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;

use crate::dump::{self, DumpAnalysis};
use crate::kb::{self, Facts, KnowledgeBase};
use crate::model::{Confidence, CrashContext, CrashReport, FivemMeta, MemoryState, Pattern, PatternFactor};
use crate::modules::ModuleClassifier;
use crate::{eventlog, fivem, gamelog, logs};

/// Bump when the analysis changes: older rows are re-analysed by the initial scan.
pub const ANALYZER_VERSION: u32 = 1;

/// FiveM folders the analysis reads (all read-only).
#[derive(Debug, Clone)]
pub struct Sources {
    pub crashes_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub citizen_dir: PathBuf,
    pub cache_dir: PathBuf,
    /// Query the Windows Event Log (off in tests).
    pub event_log: bool,
}

impl Sources {
    pub fn from_fivem_app(app: &Path) -> Self {
        Sources {
            crashes_dir: app.join("crashes"),
            logs_dir: app.join("logs"),
            citizen_dir: app.join("citizen"),
            cache_dir: app.join("data").join("cache"),
            event_log: true,
        }
    }
}

static BUILD_IN_NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)_b(\d{3,5})_").unwrap());

fn modified_ms(p: &Path) -> Option<i64> {
    std::fs::metadata(p).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_millis() as i64)
}

/// `<uuid>.dmp` → `<uuid>`.
pub fn crash_id(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
}

/// Dumps the watcher and the scan care about: `*.dmp`, not FiveM's optional `*-full.dmp` twin.
pub fn is_crash_dump(path: &Path) -> bool {
    let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    name.ends_with(".dmp") && !name.ends_with("-full.dmp")
}

pub struct Analyzer {
    pub kb: KnowledgeBase,
    pub classifier: ModuleClassifier,
    pub sources: Sources,
    crash_data: HashMap<String, String>,
}

impl Analyzer {
    pub fn new(kb: KnowledgeBase, sources: Sources) -> Self {
        let classifier = ModuleClassifier::new(kb.module_classes.clone());
        let crash_data = fivem::load_crash_data(&sources.citizen_dir.join("crash-data.json"));
        Analyzer { kb, classifier, sources, crash_data }
    }

    /// Full report for one dump. `all_patterns` = every pattern in the database; the ones that
    /// apply to this crash are kept. Blocking: run in `spawn_blocking`.
    pub fn analyze(&self, dump_path: &Path, context: CrashContext, all_patterns: &[Pattern]) -> CrashReport {
        let id = crash_id(dump_path);
        let dump_size = std::fs::metadata(dump_path).map(|m| m.len()).unwrap_or(0);
        let mtime = modified_ms(dump_path).unwrap_or_else(l911_core::now_ms);

        let (analysis, dump_error) = match dump::analyze_path(dump_path, &self.classifier) {
            Ok(a) => (Some(a), None),
            Err(e) => (None, Some(e)),
        };
        let at = analysis.as_ref().and_then(|a| a.time_ms).filter(|t| (t - mtime).abs() < 86_400_000).unwrap_or(mtime);

        // FiveM's companion `.dmp.gamelog`.
        let gamelog_path = PathBuf::from(format!("{}.gamelog", dump_path.display()));
        let glog = std::fs::read(&gamelog_path).ok().map(|b| gamelog::parse(&String::from_utf8_lossy(&b)));

        let build = glog
            .as_ref()
            .and_then(|g| g.build)
            .or_else(|| analysis.as_ref().and_then(|a| a.summary.modules.iter().find(|m| m.category == crate::model::ModuleCategory::Game)).and_then(|m| BUILD_IN_NAME.captures(&m.name)).and_then(|c| c[1].parse().ok()));

        let mut fivem_meta = FivemMeta { has_gamelog: glog.is_some(), build, ..Default::default() };
        if let Some(g) = &glog {
            fivem_meta.game_state = g.game_state.clone();
            fivem_meta.packs_used = g.packs_used;
            fivem_meta.packs_max = g.packs_max;
        }
        if let Some(a) = &analysis {
            if let (Some(m), Some(off)) = (a.summary.module.as_deref(), a.offset) {
                let sig = fivem::signature(m, off, build);
                let name = fivem::crash_words(&sig);
                fivem_meta.known_explanation = self.crash_data.get(&name).cloned();
                fivem_meta.signature = Some(sig);
                fivem_meta.name = Some(name);
            }
        }
        // crashometry is rewritten at every launch: only trust it for a crash in that launch.
        let crashometry = self.sources.cache_dir.join("crashometry");
        if modified_ms(&crashometry).is_some_and(|t| t <= at && at - t < 12 * 3_600_000) {
            if let Ok(b) = std::fs::read(&crashometry) {
                fivem_meta.gpu = fivem::parse_crashometry(&b).remove("gpu_name");
            }
        }
        let pickup = self.sources.cache_dir.join("error-pickup");
        let error_message = modified_ms(&pickup)
            .filter(|t| (t - at).abs() < 10 * 60_000)
            .and_then(|_| std::fs::read_to_string(&pickup).ok())
            .and_then(|s| fivem::parse_error_pickup(&s))
            .map(|m| logs::redact(&m));

        let (log_file, mut log_tail) = logs::crash_tail(&self.sources.logs_dir, at).map(|(n, t)| (Some(n), t)).unwrap_or((None, Vec::new()));
        if let Some(msg) = &error_message {
            log_tail.push(format!("[error-pickup] {msg}"));
        }
        let events = if self.sources.event_log { eventlog::around(at) } else { Vec::new() };

        let mut memory = analysis.as_ref().map(|a| a.memory.clone()).unwrap_or_default();
        merge_gamelog_memory(&mut memory, glog.as_ref());
        memory.vram_mb = context.vram_mb;

        let empty = Vec::new();
        let facts = Facts {
            code: analysis.as_ref().map(|a| a.code),
            module: analysis.as_ref().and_then(|a| a.summary.module.as_deref()),
            module_category: analysis.as_ref().and_then(|a| a.summary.module_category),
            access_address: analysis.as_ref().and_then(|a| a.summary.access_address.as_deref()).and_then(|s| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok()),
            modules: analysis.as_ref().map(|a| &a.summary.modules).unwrap_or(&empty),
            log: &log_tail,
            error_message: error_message.as_deref(),
            fivem_name: fivem_meta.name.as_deref(),
            fivem_known: fivem_meta.known_explanation.as_deref(),
            events: &events,
            memory: &memory,
            packs: fivem_meta.packs_used.zip(fivem_meta.packs_max),
            minutes_since_mod_change: context.minutes_since_mod_change,
        };
        let mut matches = kb::match_all(&self.kb, &facts);

        let signature = kb::signature(
            analysis.as_ref().map(|a| a.code).unwrap_or(0),
            analysis.as_ref().and_then(|a| a.summary.module.as_deref()),
            analysis.as_ref().and_then(|a| a.offset),
            build,
        );
        let short_signature = kb::short_signature(&signature);
        let patterns = crate::patterns::for_crash(
            all_patterns,
            &crate::patterns::CrashFactors {
                id: String::new(),
                server_key: context.server_key.clone(),
                server_name: context.server_name.clone(),
                profile_id: context.profile_id.clone(),
                build,
                mods: context.mods.clone(),
            },
        );
        let patterns = &patterns;
        let primary = if matches.is_empty() { None } else { Some(matches.remove(0)) };
        let (confidence, summary) = decide(primary.as_ref().map(|p| (p.confidence, p.en.title.as_str())), analysis.as_ref(), patterns);

        CrashReport {
            id,
            at: at as f64,
            dump_file: dump_path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
            dump_size: dump_size as f64,
            dump_exists: true,
            signature,
            short_signature,
            confidence,
            summary,
            primary,
            also: matches,
            dump: analysis.map(|a| a.summary),
            dump_error,
            fivem: fivem_meta,
            memory,
            context,
            events,
            log_file,
            log_tail,
            patterns: patterns.clone(),
            analyzer_version: ANALYZER_VERSION,
        }
    }
}

fn merge_gamelog_memory(m: &mut MemoryState, g: Option<&gamelog::GameLog>) {
    let Some(g) = g else { return };
    m.memory_load_pct = m.memory_load_pct.or(g.memory_load_pct);
    m.ram_total_mb = m.ram_total_mb.or(g.ram_total_mb);
    m.ram_available_mb = m.ram_available_mb.or(g.ram_free_mb);
    m.pagefile_total_mb = g.pagefile_total_mb;
    m.pagefile_free_mb = g.pagefile_free_mb;
    m.streaming_oom = g.streaming_oom;
}

/// Confidence and one-line summary (English; the UI shows the localised KB title).
pub fn decide(primary: Option<(Confidence, &str)>, analysis: Option<&DumpAnalysis>, patterns: &[Pattern]) -> (Confidence, String) {
    if let Some((c, title)) = primary {
        return (c, title.to_string());
    }
    let raw = analysis
        .map(|a| {
            let place = match (&a.summary.module, &a.summary.offset) {
                (Some(m), Some(o)) => format!("{m}+{o}"),
                _ => a.summary.exception_address.clone(),
            };
            format!("{} in {place}", a.summary.exception_name)
        })
        .unwrap_or_else(|| "Unreadable crash dump".to_string());
    // A strong pattern without a matching rule still says something (spec: "likely … or strong pattern").
    if let Some(p) = patterns.first() {
        let what = match p.factor {
            PatternFactor::Mod => "mod",
            PatternFactor::Server => "server",
            PatternFactor::Profile => "profile",
            PatternFactor::Build => "game build",
        };
        let name = p.label.clone().unwrap_or_else(|| p.value.clone());
        return (Confidence::Likely, format!("Crashes are much more frequent with {what} {name} — {raw}"));
    }
    (Confidence::Unknown, raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dump_filter() {
        assert!(is_crash_dump(Path::new("a/8bb1.dmp")));
        assert!(!is_crash_dump(Path::new("a/8bb1-full.dmp")));
        assert!(!is_crash_dump(Path::new("a/8bb1.dmp.gamelog")));
        assert_eq!(crash_id(Path::new("x/abc-123.dmp")), "abc-123");
    }

    #[test]
    fn decide_without_rules() {
        let (c, s) = decide(None, None, &[]);
        assert_eq!(c, Confidence::Unknown);
        assert!(s.contains("Unreadable"));
        let p = Pattern {
            factor: PatternFactor::Server,
            value: "k".into(),
            label: Some("Test RP".into()),
            crashes_with: 4,
            sessions_with: 5,
            crashes_without: 0,
            sessions_without: 5,
            rate_with: 0.8,
            rate_without: 0.0,
        };
        let (c, s) = decide(None, None, &[p]);
        assert_eq!(c, Confidence::Likely);
        assert!(s.contains("Test RP"));
        assert_eq!(decide(Some((Confidence::Confirmed, "GPU")), None, &[]), (Confidence::Confirmed, "GPU".into()));
    }
}
