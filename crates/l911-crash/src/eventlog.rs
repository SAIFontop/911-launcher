//! Windows Event Log correlation (read-only, through `wevtutil qe`):
//! `Application` 1000 (`Application Error`) / 1001 (`Windows Error Reporting`) and
//! `System` 4101 (`Display`, the driver-timeout recovery known as TDR), within ±2 minutes.
//!
//! Event 1000 is shared by many providers (e.g. VMware, .NET), so the provider is checked, and
//! application events are kept only when they name FiveM or GTA: other programs' crashes are
//! neither relevant nor the launcher's business.

use std::sync::LazyLock;

use regex::Regex;

use crate::model::WinEvent;

pub const WINDOW_MS: i64 = 120_000;

static EVENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<Event[ >].*?</Event>").unwrap());
static PROVIDER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"<Provider Name=['"]([^'"]+)['"]"#).unwrap());
static EVENT_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<EventID[^>]*>(\d+)</EventID>").unwrap());
static TIME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"SystemTime=['"](\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2}):(\d{2})(?:\.(\d{1,3}))?"#).unwrap());
static DATA: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<Data(?: Name=['\x22][^'\x22]*['\x22])?>(.*?)</Data>|<Data(?: Name=['\x22][^'\x22]*['\x22])?/>").unwrap());

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

fn is_game(s: &str) -> bool {
    let l = s.to_lowercase();
    l.contains("fivem") || l.contains("gta5") || l.contains("gtaprocess") || l.contains("citizenfx")
}

/// Parse `wevtutil /f:xml` output into filtered events.
pub fn parse(xml: &str) -> Vec<WinEvent> {
    let mut out = Vec::new();
    for ev in EVENT.find_iter(xml) {
        let ev = ev.as_str();
        let Some(provider) = PROVIDER.captures(ev).map(|c| c[1].to_string()) else { continue };
        let Some(id) = EVENT_ID.captures(ev).and_then(|c| c[1].parse::<u32>().ok()) else { continue };
        let Some(t) = TIME.captures(ev) else { continue };
        let n = |i: usize| t.get(i).map(|m| m.as_str().parse::<i64>().unwrap_or(0)).unwrap_or(0);
        let frac = t.get(7).map(|m| format!("{:0<3}", m.as_str()).parse::<i64>().unwrap_or(0)).unwrap_or(0);
        let at = crate::logs::utc_ms(n(1), n(2), n(3), n(4), n(5), n(6)) + frac;
        let data: Vec<String> = DATA.captures_iter(ev).map(|c| c.get(1).map(|m| unescape(m.as_str().trim())).unwrap_or_default()).collect();
        let d = |i: usize| data.get(i).cloned().unwrap_or_default();
        let (log, summary) = match (id, provider.as_str()) {
            (1000, "Application Error") => {
                if !is_game(&d(0)) {
                    continue;
                }
                ("Application", format!("{} faulted in {} ({})", d(0), d(3), d(6)))
            }
            (1001, "Windows Error Reporting") => {
                if !data.iter().any(|x| is_game(x)) {
                    continue;
                }
                // Data: bucket, bucket type, event name, response, cab id, P1..P10.
                let p: Vec<&String> = data.iter().skip(5).filter(|x| !x.is_empty()).take(4).collect();
                ("Application", format!("Windows Error Reporting: {} {}", d(2), p.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(" ")))
            }
            (4101, _) => ("System", format!("display driver {} stopped responding and was reset (TDR)", if d(0).is_empty() { "?".into() } else { d(0) })),
            _ => continue,
        };
        out.push(WinEvent { log: log.into(), id, provider, at: at as f64, summary: summary.trim().to_string() });
    }
    out
}

/// Unix ms → `YYYY-MM-DDTHH:MM:SS.000Z`.
pub fn iso(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // civil_from_days (Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.000Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

/// XPath for `wevtutil qe <log> /q:…`.
pub fn query_xpath(ids: &[u32], at_ms: i64) -> String {
    let ids = ids.iter().map(|i| format!("EventID={i}")).collect::<Vec<_>>().join(" or ");
    format!(
        "*[System[({ids}) and TimeCreated[@SystemTime>='{}' and @SystemTime<='{}']]]",
        iso(at_ms - WINDOW_MS),
        iso(at_ms + WINDOW_MS)
    )
}

#[cfg(windows)]
fn wevtutil(log: &str, xpath: &str) -> Option<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("wevtutil")
        .args(["qe", log, &format!("/q:{xpath}"), "/f:xml", "/c:50"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(not(windows))]
fn wevtutil(_log: &str, _xpath: &str) -> Option<String> {
    None
}

/// Events around `at_ms`, oldest first. Empty when the Event Log cannot be read.
pub fn around(at_ms: i64) -> Vec<WinEvent> {
    let mut all = Vec::new();
    if let Some(x) = wevtutil("Application", &query_xpath(&[1000, 1001], at_ms)) {
        all.extend(parse(&x));
    }
    if let Some(x) = wevtutil("System", &query_xpath(&[4101], at_ms)) {
        all.extend(parse(&x));
    }
    all.retain(|e| (e.at as i64 - at_ms).abs() <= WINDOW_MS);
    all.sort_by(|a, b| a.at.total_cmp(&b.at));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System><Provider Name='Application Error' Guid='{a}'/><EventID Qualifiers='0'>1000</EventID><TimeCreated SystemTime='2026-01-02T10:00:05.1234567Z'/></System><EventData><Data Name='AppName'>FiveM_b3258_GTAProcess.exe</Data><Data Name='AppVersion'>1.0</Data><Data Name='AppTimeStamp'>0</Data><Data Name='ModuleName'>nvwgf2umx.dll</Data><Data Name='ModuleVersion'>1</Data><Data Name='ModuleTimeStamp'>0</Data><Data Name='ExceptionCode'>c0000005</Data><Data Name='FaultingOffset'>0000000000001234</Data></EventData></Event><Event xmlns='x'><System><Provider Name='VMware NAT Service'/><EventID>1000</EventID><TimeCreated SystemTime='2026-01-02T10:00:06Z'/></System><EventData><Data>Service started</Data></EventData></Event><Event xmlns='x'><System><Provider Name='Application Error'/><EventID>1000</EventID><TimeCreated SystemTime='2026-01-02T10:00:07Z'/></System><EventData><Data>notepad.exe</Data></EventData></Event><Event xmlns='x'><System><Provider Name='Display'/><EventID Qualifiers='0'>4101</EventID><TimeCreated SystemTime='2026-01-02T09:59:58.5Z'/></System><EventData><Data>nvlddmkm</Data><Data/></EventData></Event>"#;

    #[test]
    fn parses_and_filters() {
        let ev = parse(XML);
        assert_eq!(ev.len(), 2, "{ev:?}");
        assert_eq!(ev[0].id, 1000);
        assert!(ev[0].summary.contains("nvwgf2umx.dll"));
        assert_eq!(ev[0].at as i64, crate::logs::utc_ms(2026, 1, 2, 10, 0, 5) + 123);
        assert_eq!(ev[1].id, 4101);
        assert!(ev[1].summary.contains("nvlddmkm"));
        assert_eq!(ev[1].at as i64, crate::logs::utc_ms(2026, 1, 2, 9, 59, 58) + 500);
    }

    #[test]
    fn iso_roundtrip() {
        let t = crate::logs::utc_ms(2026, 11, 28, 15, 7, 5);
        assert_eq!(iso(t), "2026-11-28T15:07:05.000Z");
        assert!(query_xpath(&[1000, 1001], t).contains("EventID=1000 or EventID=1001"));
        assert!(query_xpath(&[4101], t).contains("'2026-11-28T15:05:05.000Z'"));
    }
}
