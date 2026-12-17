//! Export (CSV / JSON) into `%LOCALAPPDATA%\911Launcher\exports`. Nothing leaves the PC.

use std::path::{Path, PathBuf};

use chrono::{Local, TimeZone};
use serde::Serialize;

use crate::model::{BuildAgg, CrashRecord, ExportFormat, ServerAgg, Session, StatsRange, Summary};

#[derive(Serialize)]
pub struct ExportDoc<'a> {
    pub app: &'static str,
    pub generated_at: i64,
    pub range: StatsRange,
    pub summary: &'a Summary,
    pub sessions: &'a [Session],
    pub by_server: &'a [ServerAgg],
    pub by_build: &'a [BuildAgg],
    pub crashes: &'a [CrashRecord],
}

fn local_time(ms: i64) -> String {
    Local.timestamp_millis_opt(ms).single().map(|d| d.format("%Y-%m-%d %H:%M:%S").to_string()).unwrap_or_default()
}

fn csv_field(s: &str) -> String {
    // Also neutralises spreadsheet formulas (a server name starting with `=`).
    let s = if s.starts_with(['=', '+', '-', '@']) { format!("'{s}") } else { s.to_string() };
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

fn opt<T: ToString>(v: Option<T>) -> String {
    v.map(|v| v.to_string()).unwrap_or_default()
}

fn f1(v: Option<f32>) -> String {
    v.map(|v| format!("{v:.1}")).unwrap_or_default()
}

pub const CSV_HEADER: &str =
    "id,game_id,started_at,ended_at,started_local,duration_s,server_key,server_name,endpoint,profile_id,build,avg_fps,low1,avg_ping,crashed,end_reason,mods";

/// One row per session. UTF-8 with BOM so spreadsheet apps read Arabic server names correctly.
pub fn sessions_csv(sessions: &[Session]) -> String {
    let mut out = String::from("\u{feff}");
    out.push_str(CSV_HEADER);
    out.push_str("\r\n");
    for s in sessions {
        let cols = [
            s.id.to_string(),
            s.game_id.to_string(),
            s.started_at.to_string(),
            opt(s.ended_at),
            local_time(s.started_at),
            s.duration_s.to_string(),
            csv_field(s.server_key.as_deref().unwrap_or_default()),
            csv_field(s.server_name.as_deref().unwrap_or_default()),
            csv_field(s.endpoint.as_deref().unwrap_or_default()),
            csv_field(s.profile_id.as_deref().unwrap_or_default()),
            opt(s.build),
            f1(s.avg_fps),
            f1(s.low1),
            f1(s.avg_ping),
            (s.crashed as u8).to_string(),
            s.end_reason.map(|r| r.as_str().to_string()).unwrap_or_default(),
            csv_field(&s.mods.join(";")),
        ];
        out.push_str(&cols.join(","));
        out.push_str("\r\n");
    }
    out
}

pub fn file_name(format: ExportFormat, range: StatsRange, now: i64) -> String {
    let stamp = Local.timestamp_millis_opt(now).single().map(|d| d.format("%Y%m%d-%H%M%S").to_string()).unwrap_or_else(|| now.to_string());
    let range = serde_json::to_value(range).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
    let ext = match format {
        ExportFormat::Csv => "csv",
        ExportFormat::Json => "json",
    };
    format!("911-stats-{range}-{stamp}.{ext}")
}

/// Writes the export atomically and returns its path.
pub fn write(dir: &Path, name: &str, contents: &[u8]) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(name);
    l911_core::fsutil::write_atomic(&path, contents).map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::EndReason;

    #[test]
    fn csv_escapes_and_neutralises_formulas() {
        let s = Session {
            id: 1,
            game_id: 1,
            started_at: 0,
            ended_at: Some(60_000),
            duration_s: 60,
            server_key: Some("abc".into()),
            server_name: Some("=HYPERLINK(\"x\"), \"RP\"".into()),
            endpoint: Some("1.2.3.4:30120".into()),
            profile_id: None,
            build: Some(3258),
            avg_fps: Some(91.26),
            low1: None,
            avg_ping: None,
            crashed: true,
            end_reason: Some(EndReason::Crash),
            mods: vec!["a".into(), "b".into()],
        };
        let csv = sessions_csv(&[s]);
        let lines: Vec<&str> = csv.trim_start_matches('\u{feff}').split("\r\n").collect();
        assert_eq!(lines[0], CSV_HEADER);
        assert_eq!(lines[0].split(',').count(), lines[1].matches(',').count(), "one comma is inside the quoted name");
        assert!(lines[1].contains("\"'=HYPERLINK(\"\"x\"\"), \"\"RP\"\"\""));
        assert!(lines[1].contains(",91.3,"));
        assert!(lines[1].ends_with(",1,crash,a;b"));
    }

    #[test]
    fn names() {
        let n = file_name(ExportFormat::Json, StatsRange::Month, 0);
        assert!(n.starts_with("911-stats-month-") && n.ends_with(".json"), "{n}");
    }
}
