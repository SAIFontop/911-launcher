//! `<dump>.dmp.gamelog`: GTA's own debug info, written by FiveM next to the dump.
//! Only the fields below are read. Everything else (player and camera position, pool tables…)
//! is ignored and never stored or exported.

use regex::Regex;
use std::sync::LazyLock;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct GameLog {
    pub game_state: Option<String>,
    pub build: Option<u32>,
    pub memory_load_pct: Option<u32>,
    pub ram_total_mb: Option<u32>,
    pub ram_free_mb: Option<u32>,
    pub pagefile_total_mb: Option<u32>,
    pub pagefile_free_mb: Option<u32>,
    pub streaming_oom: Option<bool>,
    pub packs_used: Option<u32>,
    pub packs_max: Option<u32>,
}

static GAME_STATE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^Game State\s*:\s*(.+?)\s*$").unwrap());
static VERSION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^Version\s*:\s*(\d+)").unwrap());
static MEM_LOAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^\s*Memory Load\s*:\s*\(\s*(\d+)%\)").unwrap());
static PHYS_TOTAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^\s*Physical Total\s*:\s*\(\s*(\d+)Mb\)").unwrap());
static PHYS_FREE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^\s*Physical Free\s*:\s*\(\s*(\d+)Mb\)").unwrap());
static PF_TOTAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^\s*PageFile Total\s*:\s*\(\s*(\d+)Mb\)").unwrap());
static PF_FREE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^\s*PageFile Free\s*:\s*\(\s*(\d+)Mb\)").unwrap());
static OOM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^Is Out of memory\s*:\s*(Yes|No)").unwrap());
static PACKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^Total\s*:\s*(\d+)\s*/\s*(\d+)\s*$").unwrap());

fn num(re: &Regex, text: &str) -> Option<u32> {
    re.captures(text).and_then(|c| c[1].parse().ok())
}

pub fn parse(text: &str) -> GameLog {
    let packs = PACKS.captures(text).and_then(|c| Some((c[1].parse().ok()?, c[2].parse().ok()?)));
    GameLog {
        game_state: GAME_STATE.captures(text).map(|c| c[1].to_string()),
        build: num(&VERSION, text),
        memory_load_pct: num(&MEM_LOAD, text),
        ram_total_mb: num(&PHYS_TOTAL, text),
        ram_free_mb: num(&PHYS_FREE, text),
        pagefile_total_mb: num(&PF_TOTAL, text),
        pagefile_free_mb: num(&PF_FREE, text),
        streaming_oom: OOM.captures(text).map(|c| &c[1] == "Yes"),
        packs_used: packs.map(|p: (u32, u32)| p.0),
        packs_max: packs.map(|p| p.1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Synthetic sample in the real file's shape (docs/findings/crash.md), no real values.
    const SAMPLE: &str = "###### DEBUG INFO ######\n\n============ SYSTEM INFO ============\nGame State : Game Running\nSystem Time (0h 1m 16s)\nSystem Memory :\n  Memory Load       : (        93%)\n  Physical Total    : (      8000Mb)\n  Physical Free     : (       500Mb)\n  PageFile Total    : (     20000Mb)\n  PageFile Free     : (      1000Mb)\n\n============ MISC INFO ============\nVersion : 3258.0-dev_ng_Live\nPlayer Position (1.0;2.0;3.0)\n============ PACK INFO ============\n0x1 : a.rpf\nTotal : 100 / 4189\n\n============ STREAMING INFO ============\nIs Out of memory      : Yes : 0\n";

    #[test]
    fn parses_fields() {
        let g = parse(SAMPLE);
        assert_eq!(g.game_state.as_deref(), Some("Game Running"));
        assert_eq!(g.build, Some(3258));
        assert_eq!(g.memory_load_pct, Some(93));
        assert_eq!(g.ram_total_mb, Some(8000));
        assert_eq!(g.ram_free_mb, Some(500));
        assert_eq!(g.pagefile_total_mb, Some(20000));
        assert_eq!(g.pagefile_free_mb, Some(1000));
        assert_eq!(g.streaming_oom, Some(true));
        assert_eq!((g.packs_used, g.packs_max), (Some(100), Some(4189)));
    }

    #[test]
    fn empty_is_empty() {
        assert_eq!(parse(""), GameLog::default());
    }
}
