//! Tweaks of SYSTEM.md 2.6 ("التعديلات"). Each one has `status` (= is_applied + availability),
//! `apply` and `revert`.
//!
//! - **file** tweaks (`game.*`, `data.*`) refuse while FiveM runs, back the file up in `BackupStore`
//!   first, change only the keys they own, and revert by writing the exact previous raw values back
//!   (other edits made meanwhile survive; the backup stays as a safety net);
//! - **session** tweaks (`win.power_plan`, `win.standby_purge`, `proc.*`) are applied at PLAY by the
//!   preflight step and undone after `GameExited` through the journal (see `session.rs`);
//! - **notice** tweaks (`win.hags`) only report;
//! - `nv.profile` is disabled in this build ([`l911_helper::NVIDIA_PROFILE_DISABLED_REASON`]).
//!
//! `before` / `after` JSON returned by `apply` is stored in `tweaks_log` and is all `revert` needs.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use l911_core::helper::PriorityLevel;
use l911_core::Core;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use specta::Type;

use crate::error::{PerfError, PerfResult};
use crate::gta_settings::{self, GtaSettings};
use crate::settings::PerfSettings;
use crate::system::{close_denied, AdminApi, SystemApi, OVERLAY_BEST_PERFORMANCE, SCHEME_BALANCED, SCHEME_HIGH, SCHEME_ULTIMATE};
use crate::vram::{self, Preset, VramTable};

pub const GAME_MODE_KEY: &str = r"Software\Microsoft\GameBar";
pub const GAME_MODE_VALUE: &str = "AutoGameModeEnabled";
/// Standby purge period while playing (SYSTEM.md 2.6).
pub const STANDBY_PURGE_EVERY: std::time::Duration = std::time::Duration::from_secs(5 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum TweakKind {
    /// Stays until reverted (files, HKCU).
    Persistent,
    /// Applied at PLAY, reverted when the game exits.
    Session,
    /// Reported only.
    Notice,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum TweakLevel {
    GameSettings,
    GameData,
    Windows,
    Process,
    Driver,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RevertKind {
    Backup,
    PreviousValue,
    StopTask,
    EndsWithProcess,
    Relaunch,
    NoticeOnly,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct TweakInfo {
    pub id: String,
    pub level: TweakLevel,
    pub kind: TweakKind,
    pub needs_admin: bool,
    pub revert: RevertKind,
    pub available: bool,
    /// Why it is unavailable, or a short state line (e.g. "estimate 74 % of 8188 MB").
    pub detail: Option<String>,
    /// Currently in effect.
    pub applied: bool,
    /// Session tweaks: applied at every PLAY.
    pub enabled: bool,
    /// Last measured effect (from the benchmarks around the last apply).
    pub fps_before: Option<f32>,
    pub fps_after: Option<f32>,
}

#[derive(Debug, Clone, Copy)]
pub struct Meta {
    pub id: &'static str,
    pub level: TweakLevel,
    pub kind: TweakKind,
    pub needs_admin: bool,
    pub revert: RevertKind,
}

pub const ALL: &[Meta] = &[
    Meta { id: "game.preset_low", level: TweakLevel::GameSettings, kind: TweakKind::Persistent, needs_admin: false, revert: RevertKind::Backup },
    Meta { id: "game.preset_medium", level: TweakLevel::GameSettings, kind: TweakKind::Persistent, needs_admin: false, revert: RevertKind::Backup },
    Meta { id: "game.preset_high", level: TweakLevel::GameSettings, kind: TweakKind::Persistent, needs_admin: false, revert: RevertKind::Backup },
    Meta { id: "game.preset_ultra", level: TweakLevel::GameSettings, kind: TweakKind::Persistent, needs_admin: false, revert: RevertKind::Backup },
    Meta { id: "game.vram_guard", level: TweakLevel::GameSettings, kind: TweakKind::Persistent, needs_admin: false, revert: RevertKind::Backup },
    Meta { id: "data.light_effects", level: TweakLevel::GameData, kind: TweakKind::Persistent, needs_admin: false, revert: RevertKind::Backup },
    Meta { id: "win.power_plan", level: TweakLevel::Windows, kind: TweakKind::Session, needs_admin: true, revert: RevertKind::PreviousValue },
    Meta { id: "win.game_mode", level: TweakLevel::Windows, kind: TweakKind::Persistent, needs_admin: false, revert: RevertKind::PreviousValue },
    Meta { id: "win.hags", level: TweakLevel::Windows, kind: TweakKind::Notice, needs_admin: true, revert: RevertKind::NoticeOnly },
    Meta { id: "win.standby_purge", level: TweakLevel::Windows, kind: TweakKind::Session, needs_admin: true, revert: RevertKind::StopTask },
    Meta { id: "proc.priority", level: TweakLevel::Process, kind: TweakKind::Session, needs_admin: true, revert: RevertKind::EndsWithProcess },
    Meta { id: "proc.close_apps", level: TweakLevel::Process, kind: TweakKind::Session, needs_admin: false, revert: RevertKind::Relaunch },
    Meta { id: "nv.profile", level: TweakLevel::Driver, kind: TweakKind::Session, needs_admin: true, revert: RevertKind::PreviousValue },
];

pub fn meta(id: &str) -> PerfResult<Meta> {
    ALL.iter().copied().find(|m| m.id == id).ok_or_else(|| PerfError::UnknownTweak(id.to_string()))
}

fn preset_of(id: &str) -> Option<Preset> {
    Preset::ALL.into_iter().find(|p| id.strip_prefix("game.preset_") == Some(p.id()))
}

/// `visualsettings.dat` keys of `data.light_effects` and the factor applied to them (volumetric light
/// cones and coronas are the costly light effects). Only keys present in the file are touched.
pub const LIGHT_EFFECT_KEYS: &[(&str, f64)] = &[
    ("car.headlight.volume.intensityScale", 0.5),
    ("car.headlight.volume.sizeScale", 0.6),
    ("car.headlight.volume.outerIntensity", 0.5),
    ("heli.searchlight.volume.intensityScale", 0.5),
    ("defaultsearchlight.volume.intensityScale", 0.5),
    ("misc.coronas.intensityScale", 0.7),
    ("misc.coronas.sizeScale", 0.8),
];

/// Live in-memory state of session tweaks (tasks, pids). Lives as long as the app.
#[derive(Default)]
pub struct SessionState {
    pub standby_task: Mutex<Option<tokio::task::JoinHandle<()>>>,
    pub priority_pid: Mutex<Option<u32>>,
}

/// Everything a tweak touches. Built by the service; tests build it on fakes and temp dirs.
pub struct TweakEnv {
    pub core: Arc<Core>,
    pub sys: Arc<dyn SystemApi>,
    pub admin: Arc<dyn AdminApi>,
    pub session: Arc<SessionState>,
    pub settings: PerfSettings,
    /// `%APPDATA%\CitizenFX\gta5_settings.xml`
    pub gta_settings: Option<PathBuf>,
    /// `FiveM.app\citizen\common\data\visualsettings.dat`
    pub visualsettings: Option<PathBuf>,
    pub vram_table: VramTable,
    pub vram_factor: f64,
    pub vram_total_mb: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    pub available: bool,
    pub applied: bool,
    pub detail: Option<String>,
}

/// Result of `apply`: stored as `before_json` / `after_json`.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub before: Value,
    pub after: Value,
}

impl TweakEnv {
    fn gta_path(&self) -> PerfResult<PathBuf> {
        self.gta_settings
            .clone()
            .filter(|p| p.is_file())
            .ok_or_else(|| PerfError::Unavailable("gta5_settings.xml not found (start FiveM once)".into()))
    }

    fn read_gta(&self) -> PerfResult<(PathBuf, String, GtaSettings)> {
        let p = self.gta_path()?;
        let text = std::fs::read_to_string(&p).map_err(|e| PerfError::SettingsFile(format!("{}: {e}", p.display())))?;
        let s = GtaSettings::parse(&text);
        Ok((p, text, s))
    }

    fn visual_path(&self) -> PerfResult<PathBuf> {
        self.visualsettings.clone().filter(|p| p.is_file()).ok_or_else(|| {
            PerfError::Unavailable("no visualsettings.dat override in citizen\\common\\data".into())
        })
    }

    fn game_pid(&self) -> Option<u32> {
        self.core.game.status().game_pid
    }
}

// ------------------------------------------------------------------ status

pub fn status(env: &TweakEnv, id: &str, open_apply: Option<&Value>) -> PerfResult<Status> {
    let m = meta(id)?;
    let ok = |applied: bool, detail: Option<String>| Ok(Status { available: true, applied, detail });
    let na = |e: PerfError| Ok(Status { available: false, applied: false, detail: Some(e.to_string()) });
    if let Some(p) = preset_of(id) {
        let (_, _, s) = match env.read_gta() {
            Ok(v) => v,
            Err(e) => return na(e),
        };
        let want = p.for_card(&env.vram_table, &s, env.vram_factor, env.vram_total_mb);
        return ok(gta_settings::matches(&s, &want), None);
    }
    match m.id {
        "game.vram_guard" => {
            let (_, _, s) = match env.read_gta() {
                Ok(v) => v,
                Err(e) => return na(e),
            };
            let Some(total) = env.vram_total_mb else {
                return na(PerfError::Unavailable("VRAM size unknown (no NVIDIA driver)".into()));
            };
            let e = vram::estimate(&env.vram_table, &s, env.vram_factor, Some(total));
            let detail = Some(format!("{}|{}", e.total_mb, total));
            let applied = open_apply.is_some_and(|a| changes_still_in_file(a, &s));
            ok(applied, detail)
        }
        "data.light_effects" => match env.visual_path() {
            Err(e) => na(e),
            Ok(p) => {
                let text = std::fs::read_to_string(&p).unwrap_or_default();
                let applied = open_apply.and_then(|a| a.get("values")).and_then(Value::as_object).is_some_and(|vals| {
                    let cur = visual_values(&text);
                    vals.iter().all(|(k, v)| cur.get(k).map(String::as_str) == v.as_str())
                });
                ok(applied, None)
            }
        },
        "win.power_plan" => {
            let active = env.sys.active_power_scheme().unwrap_or_default();
            let overlay = env.sys.power_overlay();
            if active == SCHEME_HIGH || active == SCHEME_ULTIMATE {
                return ok(true, Some("high".into()));
            }
            if active == SCHEME_BALANCED && overlay.as_deref() == Some(OVERLAY_BEST_PERFORMANCE) {
                return ok(true, Some("best_performance_mode".into()));
            }
            if power_target(env.sys.as_ref()).is_none() {
                return na(PerfError::Unavailable("no High performance plan on this PC".into()));
            }
            ok(false, None)
        }
        "win.game_mode" => {
            let v = env.sys.reg_get_dword(GAME_MODE_KEY, GAME_MODE_VALUE)?;
            // Absent = Windows default, which is on.
            ok(v != Some(0), None)
        }
        "win.hags" => match env.sys.hags_enabled() {
            Some(on) => ok(on, Some("notice".into())),
            None => na(PerfError::Unavailable("not supported by this GPU/driver".into())),
        },
        "win.standby_purge" => {
            let running = env.session.standby_task.lock().expect("session").as_ref().is_some_and(|h| !h.is_finished());
            ok(running, None)
        }
        "proc.priority" => {
            let pid = *env.session.priority_pid.lock().expect("session");
            ok(pid.is_some_and(|p| env.sys.is_alive(p)), None)
        }
        "proc.close_apps" => {
            let list: Vec<&String> = env.settings.close_apps.iter().filter(|n| !close_denied(n)).collect();
            if list.is_empty() {
                return na(PerfError::Unavailable("no apps chosen".into()));
            }
            ok(open_apply.is_some(), Some(list.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")))
        }
        "nv.profile" => na(PerfError::Unavailable(l911_helper::NVIDIA_PROFILE_DISABLED_REASON.into())),
        _ => Err(PerfError::UnknownTweak(id.into())),
    }
}

fn changes_still_in_file(apply_after: &Value, s: &GtaSettings) -> bool {
    let Some(ch) = apply_after.get("changes").and_then(Value::as_object) else { return false };
    ch.iter().all(|(k, v)| match (s.get_f64(k), v.as_f64()) {
        (Some(a), Some(b)) => (a - b).abs() < 1e-4,
        _ => false,
    })
}

fn power_target(sys: &dyn SystemApi) -> Option<&'static str> {
    [SCHEME_ULTIMATE, SCHEME_HIGH].into_iter().find(|g| sys.power_scheme_exists(g))
}

// ------------------------------------------------------------------ apply

/// Read-only "before" of session tweaks, known **before** anything changes (journal payload).
pub fn plan_session(env: &TweakEnv, id: &str) -> PerfResult<Value> {
    Ok(match id {
        "win.power_plan" => json!({ "previous": env.sys.active_power_scheme() }),
        "proc.close_apps" => {
            let wanted: Vec<String> = env.settings.close_apps.iter().filter(|n| !close_denied(n)).map(|n| n.to_ascii_lowercase()).collect();
            let procs: Vec<Value> = env
                .sys
                .processes()
                .into_iter()
                .filter(|p| wanted.contains(&p.name.to_ascii_lowercase()))
                .map(|p| json!({ "pid": p.pid, "name": p.name, "exe": p.exe }))
                .collect();
            json!({ "closed": procs })
        }
        "proc.priority" => json!({ "pid": env.game_pid() }),
        _ => json!({}),
    })
}

pub async fn apply(env: &TweakEnv, id: &str) -> PerfResult<Change> {
    let m = meta(id)?;
    if let Some(p) = preset_of(id) {
        let (_, _, s) = env.read_gta()?;
        let want = p.for_card(&env.vram_table, &s, env.vram_factor, env.vram_total_mb);
        return apply_gta(env, id, want).await;
    }
    match m.id {
        "game.vram_guard" => {
            let (_, _, s) = env.read_gta()?;
            let total = env.vram_total_mb.ok_or_else(|| PerfError::Unavailable("VRAM size unknown".into()))?;
            let ch = vram::guard_changes(&env.vram_table, &s, env.vram_factor, total, 90.0);
            apply_gta(env, id, ch).await
        }
        "data.light_effects" => apply_visual(env).await,
        "win.game_mode" => {
            let previous = env.sys.reg_get_dword(GAME_MODE_KEY, GAME_MODE_VALUE)?;
            env.sys.reg_set_dword(GAME_MODE_KEY, GAME_MODE_VALUE, Some(1))?;
            Ok(Change { before: json!({ "previous": previous }), after: json!({ "value": 1 }) })
        }
        "win.hags" => Err(PerfError::Unavailable(
            "notice only: Settings > System > Display > Graphics > Hardware-accelerated GPU scheduling, then restart".into(),
        )),
        "nv.profile" => Err(PerfError::Unavailable(l911_helper::NVIDIA_PROFILE_DISABLED_REASON.into())),
        _ => {
            let before = plan_session(env, id)?;
            apply_session(env, id, before).await
        }
    }
}

/// Applies a session tweak whose `before` was planned (and journaled) already.
pub async fn apply_session(env: &TweakEnv, id: &str, before: Value) -> PerfResult<Change> {
    match id {
        "win.power_plan" => {
            let st = status(env, id, None)?;
            if st.applied {
                // Already at maximum (High/Ultimate plan, or Balanced + Best performance mode): nothing to do.
                return Ok(Change { before: json!({ "previous": null, "noop": st.detail }), after: json!({}) });
            }
            let target = power_target(env.sys.as_ref()).ok_or_else(|| PerfError::Unavailable("no High performance plan".into()))?;
            let previous = env.admin.set_power_plan(target).await?;
            Ok(Change { before: json!({ "previous": previous }), after: json!({ "scheme": target }) })
        }
        "win.standby_purge" => {
            env.admin.purge_standby_list().await?;
            let admin = env.admin.clone();
            let task = tokio::spawn(async move {
                loop {
                    tokio::time::sleep(STANDBY_PURGE_EVERY).await;
                    if let Err(e) = admin.purge_standby_list().await {
                        tracing::warn!(%e, "standby purge failed");
                    }
                }
            });
            if let Some(old) = env.session.standby_task.lock().expect("session").replace(task) {
                old.abort();
            }
            Ok(Change { before: json!({}), after: json!({ "every_s": STANDBY_PURGE_EVERY.as_secs() }) })
        }
        "proc.priority" => {
            let pid = before.get("pid").and_then(Value::as_u64).map(|p| p as u32).or_else(|| env.game_pid()).ok_or(PerfError::GameNotRunning)?;
            env.admin.set_process_priority(pid, PriorityLevel::High).await?;
            *env.session.priority_pid.lock().expect("session") = Some(pid);
            Ok(Change { before: json!({ "pid": pid, "previous": "normal" }), after: json!({ "pid": pid, "level": "high" }) })
        }
        "proc.close_apps" => {
            let mut closed = Vec::new();
            let mut failed = Vec::new();
            for p in before.get("closed").and_then(Value::as_array).cloned().unwrap_or_default() {
                let pid = p.get("pid").and_then(Value::as_u64).unwrap_or(0) as u32;
                match env.sys.close_process(pid) {
                    Ok(()) => closed.push(p),
                    Err(e) => failed.push(json!({ "name": p.get("name"), "error": e.to_string() })),
                }
            }
            Ok(Change { before: json!({ "closed": closed }), after: json!({ "failed": failed }) })
        }
        other => Err(PerfError::UnknownTweak(other.into())),
    }
}

async fn apply_gta(env: &TweakEnv, id: &str, changes: BTreeMap<String, f64>) -> PerfResult<Change> {
    env.core.ensure_can_write()?;
    let (path, text, s) = env.read_gta()?;
    let effective: BTreeMap<String, f64> = changes.into_iter().filter(|(k, v)| s.get_f64(k).is_none_or(|cur| (cur - v).abs() > 1e-4)).collect();
    if effective.is_empty() {
        return Ok(Change { before: json!({ "values": {}, "backup_id": null }), after: json!({ "changes": {} }) });
    }
    let previous: BTreeMap<String, String> = effective.keys().filter_map(|k| s.values.get(k).map(|v| (k.clone(), v.clone()))).collect();
    let new_text = gta_settings::apply_changes(&text, &effective)?;
    let backup = env.core.backups.capture_async(vec![path.clone()], format!("perf: {id}"), "perf".into()).await?;
    env.core.ensure_can_write()?;
    l911_core::fsutil::write_atomic(&path, new_text.as_bytes())?;
    Ok(Change {
        before: json!({ "values": previous, "backup_id": backup.id, "path": path }),
        after: json!({ "changes": effective }),
    })
}

/// `key value` lines of visualsettings.dat (comments `#`/`//` skipped).
pub fn visual_values(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .filter_map(|l| {
            let t = l.trim();
            if t.is_empty() || t.starts_with('#') || t.starts_with("//") {
                return None;
            }
            let mut it = t.split_whitespace();
            Some((it.next()?.to_string(), it.next()?.to_string()))
        })
        .collect()
}

/// Rewrites the value of `key` on its line, keeping indentation, separator and trailing text.
fn set_visual(text: &str, key: &str, value: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let t = line.trim_start();
        let indent = &line[..line.len() - t.len()];
        let k_end = t.find(char::is_whitespace).unwrap_or(t.len());
        if &t[..k_end] != key {
            out.push_str(line);
            continue;
        }
        let rest = &t[k_end..];
        let ws_end = rest.find(|c: char| !c.is_whitespace() || c == '\n').unwrap_or(rest.len());
        let (ws, after) = rest.split_at(ws_end);
        let val_end = after.find(char::is_whitespace).unwrap_or(after.len());
        out.push_str(indent);
        out.push_str(key);
        out.push_str(if ws.is_empty() { " " } else { ws });
        out.push_str(value);
        out.push_str(&after[val_end..]);
    }
    out
}

async fn apply_visual(env: &TweakEnv) -> PerfResult<Change> {
    env.core.ensure_can_write()?;
    let path = env.visual_path()?;
    let text = std::fs::read_to_string(&path).map_err(|e| PerfError::SettingsFile(e.to_string()))?;
    let cur = visual_values(&text);
    let mut new_text = text.clone();
    let mut previous = BTreeMap::new();
    let mut values = BTreeMap::new();
    for (k, factor) in LIGHT_EFFECT_KEYS {
        let Some(raw) = cur.get(*k) else { continue };
        let Ok(v) = raw.parse::<f64>() else { continue };
        let nv = format!("{:.4}", v * factor);
        new_text = set_visual(&new_text, k, &nv);
        previous.insert(k.to_string(), raw.clone());
        values.insert(k.to_string(), nv);
    }
    if previous.is_empty() {
        return Err(PerfError::Unavailable("visualsettings.dat has none of the light-effect keys".into()));
    }
    let backup = env.core.backups.capture_async(vec![path.clone()], "perf: data.light_effects".into(), "perf".into()).await?;
    env.core.ensure_can_write()?;
    l911_core::fsutil::write_atomic(&path, new_text.as_bytes())?;
    Ok(Change { before: json!({ "values": previous, "backup_id": backup.id, "path": path }), after: json!({ "values": values }) })
}

// ------------------------------------------------------------------ revert

pub async fn revert(env: &TweakEnv, id: &str, before: &Value) -> PerfResult<()> {
    let m = meta(id)?;
    match m.id {
        _ if preset_of(id).is_some() || id == "game.vram_guard" => {
            let prev = raw_values(before);
            if prev.is_empty() {
                return Ok(());
            }
            env.core.ensure_can_write()?;
            let (path, text, _) = env.read_gta()?;
            let new_text = apply_raw_gta(&text, &prev)?;
            env.core.backups.capture_async(vec![path.clone()], format!("perf: revert {id}"), "perf".into()).await?;
            l911_core::fsutil::write_atomic(&path, new_text.as_bytes())?;
            Ok(())
        }
        "data.light_effects" => {
            let prev = raw_values(before);
            env.core.ensure_can_write()?;
            let path = env.visual_path()?;
            let mut text = std::fs::read_to_string(&path).map_err(|e| PerfError::SettingsFile(e.to_string()))?;
            for (k, v) in &prev {
                text = set_visual(&text, k, v);
            }
            env.core.backups.capture_async(vec![path.clone()], "perf: revert data.light_effects".into(), "perf".into()).await?;
            l911_core::fsutil::write_atomic(&path, text.as_bytes())?;
            Ok(())
        }
        "win.game_mode" => {
            let prev = before.get("previous").and_then(Value::as_u64).map(|v| v as u32);
            env.sys.reg_set_dword(GAME_MODE_KEY, GAME_MODE_VALUE, prev)
        }
        "win.power_plan" => match before.get("previous").and_then(Value::as_str) {
            Some(prev) if env.sys.active_power_scheme().as_deref() != Some(prev) => env.admin.restore_power_plan(Some(prev)).await,
            _ => Ok(()),
        },
        "win.standby_purge" => {
            if let Some(h) = env.session.standby_task.lock().expect("session").take() {
                h.abort();
            }
            Ok(())
        }
        "proc.priority" => {
            let pid = before.get("pid").and_then(Value::as_u64).map(|p| p as u32);
            let mut cur = env.session.priority_pid.lock().expect("session").take();
            if let Some(pid) = pid.or(cur.take()) {
                if env.sys.is_alive(pid) {
                    env.admin.set_process_priority(pid, PriorityLevel::Normal).await?;
                }
            }
            Ok(())
        }
        "proc.close_apps" => {
            if !env.settings.relaunch_closed_apps {
                return Ok(());
            }
            let running: Vec<String> = env.sys.processes().into_iter().map(|p| p.name.to_ascii_lowercase()).collect();
            for p in before.get("closed").and_then(Value::as_array).cloned().unwrap_or_default() {
                let name = p.get("name").and_then(Value::as_str).unwrap_or_default().to_ascii_lowercase();
                if running.contains(&name) {
                    continue;
                }
                if let Some(exe) = p.get("exe").and_then(Value::as_str) {
                    env.sys.start_process(std::path::Path::new(exe))?;
                }
            }
            Ok(())
        }
        "win.hags" | "nv.profile" => Ok(()),
        other => Err(PerfError::UnknownTweak(other.into())),
    }
}

fn raw_values(before: &Value) -> BTreeMap<String, String> {
    before
        .get("values")
        .and_then(Value::as_object)
        .map(|o| o.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string()))).collect())
        .unwrap_or_default()
}

/// Puts raw `value="…"` strings back verbatim.
fn apply_raw_gta(xml: &str, values: &BTreeMap<String, String>) -> PerfResult<String> {
    let mut out = xml.to_string();
    for (key, raw) in values {
        let open = format!("<{key} ");
        let Some(start) = out.find(&open) else { continue };
        let Some(rel) = out[start..].find("value=\"") else { continue };
        let vpos = start + rel + 7;
        let Some(vlen) = out[vpos..].find('"') else { continue };
        out.replace_range(vpos..vpos + vlen, raw);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visual_edit_keeps_layout() {
        let text = "# lights\ncar.headlight.volume.intensityScale\t1.0\n  misc.coronas.sizeScale   2.5   // tail\nother 3\n";
        let out = set_visual(text, "misc.coronas.sizeScale", "2.0000");
        assert_eq!(out, "# lights\ncar.headlight.volume.intensityScale\t1.0\n  misc.coronas.sizeScale   2.0000   // tail\nother 3\n");
        let out = set_visual(&out, "car.headlight.volume.intensityScale", "0.5000");
        assert!(out.contains("car.headlight.volume.intensityScale\t0.5000\n"));
        assert_eq!(set_visual(&set_visual(&out, "car.headlight.volume.intensityScale", "1.0"), "misc.coronas.sizeScale", "2.5"), text);
        assert_eq!(visual_values(text).get("other").map(String::as_str), Some("3"));
    }
}
