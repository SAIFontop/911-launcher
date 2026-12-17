//! Section: mods (SYSTEM.md 2.3). UI: `ui/src/features/mods`.
//! Commands are called from the UI as `plugin:l911-mods|<command>` (typed: `ipc.gen.ts`).
//!
//! Model: every mod is a set of targets (`file:`, `rpf:`, `val:`). The disk is recomputed from
//! the game's base + enabled mods in load order ([`engine`]); install / toggle / uninstall /
//! profiles / PLAY session-disable are "change the DB, then reconcile", with a BackupStore
//! capture and a journal entry first and a full restore on any failure.
//!
//! Crash correlation: [`service::ModsService::active`] (`active` command) and the Tauri event
//! `mods://active-set` (`ActiveSet{mod_ids, at}`) after every change.

pub mod archive;
pub mod db;
pub mod detect;
pub mod engine;
pub mod error;
pub mod layout;
pub mod model;
pub mod rules;
pub mod service;
pub mod staging;
pub mod xmledit;

use l911_core::events::CoreEvent;
use l911_core::preflight::order;
use l911_core::{async_trait, CoreExt, ErrorPayload, IpcResult, PreflightCtx, PreflightStep, StepOutcome};
use model::*;
use service::{AsyncCapture, ModsService};
use std::path::PathBuf;
use std::sync::{Arc, Weak};
use tauri::{
    plugin::{Builder, TauriPlugin},
    Emitter, Manager, Runtime, State,
};

/// Managed state of this plugin.
pub type ModsState = Arc<ModsService>;

#[tauri::command]
fn ping() -> &'static str {
    "mods ok"
}

#[tauri::command]
async fn status(mods: State<'_, ModsState>) -> IpcResult<ModsStatus> {
    Ok(mods.status().await)
}

#[tauri::command]
fn list(mods: State<'_, ModsState>) -> IpcResult<Vec<ModInfo>> {
    Ok(mods.list()?)
}

#[tauri::command]
fn files(mods: State<'_, ModsState>, mod_id: String) -> IpcResult<Vec<ModFileRow>> {
    Ok(mods.files(&mod_id)?)
}

/// The mods FiveM loads right now (crash correlation).
#[tauri::command]
fn active(mods: State<'_, ModsState>) -> IpcResult<ActiveSet> {
    Ok(mods.active()?)
}

/// Steps 1–3: copy into staging, unpack (zip-slip / bomb guards), detect, security scan.
#[tauri::command]
async fn import(mods: State<'_, ModsState>, path: String) -> IpcResult<StagingInfo> {
    Ok(mods.import(&PathBuf::from(path)).await?)
}

/// Steps 3–5: the plan shown to the user.
#[tauri::command]
async fn plan(mods: State<'_, ModsState>, staging_id: String, opts: InstallOptions) -> IpcResult<Plan> {
    Ok(mods.plan(&staging_id, &opts).await?)
}

/// Step 6 is this call; 7–10 follow, progress on `mods://progress`.
#[tauri::command]
async fn install(mods: State<'_, ModsState>, staging_id: String, opts: InstallOptions) -> IpcResult<ModInfo> {
    Ok(mods.install(&staging_id, opts).await?)
}

#[tauri::command]
fn discard(mods: State<'_, ModsState>, staging_id: String) {
    mods.discard(&staging_id)
}

#[tauri::command]
async fn uninstall(mods: State<'_, ModsState>, mod_id: String) -> IpcResult<()> {
    Ok(mods.uninstall(&mod_id).await?)
}

#[tauri::command]
async fn toggle(mods: State<'_, ModsState>, mod_id: String, on: bool) -> IpcResult<ModInfo> {
    Ok(mods.toggle(&mod_id, on).await?)
}

/// `ids[0]` has the highest priority.
#[tauri::command]
async fn set_load_order(mods: State<'_, ModsState>, ids: Vec<String>) -> IpcResult<Vec<ModInfo>> {
    Ok(mods.set_load_order(ids).await?)
}

#[tauri::command]
fn conflicts(mods: State<'_, ModsState>) -> IpcResult<Vec<Conflict>> {
    Ok(mods.conflicts()?)
}

/// Read-only: mods whose files are not on disk as the launcher left them + unresolved conflicts
/// (Repair checks `mods.broken` / `mods.conflicts`).
#[tauri::command]
async fn health(mods: State<'_, ModsState>) -> IpcResult<ModsHealth> {
    Ok(mods.health().await?)
}

/// `mod_id: null` → back to load order.
#[tauri::command]
async fn conflict_pick(mods: State<'_, ModsState>, target: String, mod_id: Option<String>) -> IpcResult<Vec<Conflict>> {
    Ok(mods.conflict_pick(&target, mod_id).await?)
}

/// What a server with `pure_level` would block (and weapon edits off private servers).
#[tauri::command]
fn compat(mods: State<'_, ModsState>, pure_level: u8, server_key: Option<String>) -> IpcResult<CompatReport> {
    Ok(mods.compat(pure_level, server_key.as_deref())?)
}

#[tauri::command]
fn profiles(mods: State<'_, ModsState>) -> IpcResult<Vec<Profile>> {
    Ok(mods.profiles()?)
}

#[tauri::command]
fn profile_save(mods: State<'_, ModsState>, profile: Profile) -> IpcResult<Profile> {
    Ok(mods.profile_save(profile)?)
}

#[tauri::command]
fn profile_delete(mods: State<'_, ModsState>, id: String) -> IpcResult<()> {
    Ok(mods.profile_delete(&id)?)
}

#[tauri::command]
async fn profile_activate(mods: State<'_, ModsState>, id: String) -> IpcResult<Profile> {
    Ok(mods.profile_activate(&id).await?)
}

/// Profile PLAY applies for this server (`profile_id: null` removes the binding).
#[tauri::command]
fn profile_bind(mods: State<'_, ModsState>, server_key: String, profile_id: Option<String>) -> IpcResult<()> {
    Ok(mods.profile_bind(&server_key, profile_id)?)
}

#[tauri::command]
async fn weapons(mods: State<'_, ModsState>) -> IpcResult<WeaponsView> {
    Ok(mods.weapons().await)
}

/// Refused (`mods.locked`) unless local play or a server in "My private servers".
#[tauri::command]
async fn weapon_apply(mods: State<'_, ModsState>, ctx: WeaponContext, changes: Vec<WeaponChange>) -> IpcResult<()> {
    Ok(mods.weapon_apply(ctx, changes).await?)
}

#[tauri::command]
async fn weapon_preview(mods: State<'_, ModsState>, weapon: String) -> IpcResult<WeaponPreview> {
    Ok(mods.weapon_preview(&weapon).await?)
}

#[tauri::command]
fn graphics_schema(mods: State<'_, ModsState>) -> IpcResult<GraphicsSchema> {
    Ok(mods.visual_schema()?)
}

/// `visualsettings` | `weather` | `timecycle:<w_name>`.
#[tauri::command]
async fn graphics_doc(mods: State<'_, ModsState>, file: String) -> IpcResult<GraphicsDoc> {
    Ok(mods.graphics_doc(&file).await)
}

/// `value: null` removes the edit (back to the game value).
#[tauri::command]
async fn graphics_apply(mods: State<'_, ModsState>, changes: Vec<GraphicsChange>) -> IpcResult<()> {
    Ok(mods.visual_apply(changes).await?)
}

#[tauri::command]
async fn preset_apply(mods: State<'_, ModsState>, id: String, on: bool) -> IpcResult<()> {
    Ok(mods.preset_apply(&id, on).await?)
}

#[tauri::command]
fn settings_get(mods: State<'_, ModsState>) -> ModsSettings {
    mods.get_settings()
}

#[tauri::command]
fn settings_set(mods: State<'_, ModsState>, settings: ModsSettings) -> IpcResult<ModsSettings> {
    Ok(mods.save_settings(settings)?)
}

pub fn ipc<R: Runtime>() -> tauri_specta::Builder<R> {
    tauri_specta::Builder::<R>::new()
        .plugin_name("l911-mods")
        .commands(tauri_specta::collect_commands![
            ping,
            status,
            list,
            files,
            active,
            import,
            plan,
            install,
            discard,
            uninstall,
            toggle,
            set_load_order,
            conflicts,
            health,
            conflict_pick,
            compat,
            profiles,
            profile_save,
            profile_delete,
            profile_activate,
            profile_bind,
            weapons,
            weapon_apply,
            weapon_preview,
            graphics_schema,
            graphics_doc,
            graphics_apply,
            preset_apply,
            settings_get,
            settings_set,
        ])
        .typ::<Progress>()
        .disable_serde_phases()
        .dangerously_cast_bigints_to_number()
}

// ------------------------------------------------------------------ PLAY steps

struct CtxCapture<'a>(&'a PreflightCtx, &'static str);

#[async_trait]
impl AsyncCapture for CtxCapture<'_> {
    async fn capture(self, paths: Vec<PathBuf>) -> error::Result<()> {
        self.0.temp_change_files(self.1, paths, "mods disabled for this server (pureLevel)").await?;
        Ok(())
    }
}

/// Step 4 (40): disables, for this session only, what the server's pureLevel would block
/// (and weapon stat edits unless the server is one of "My private servers").
pub struct CompatStep(pub Weak<ModsService>);

#[async_trait]
impl PreflightStep for CompatStep {
    fn id(&self) -> &str {
        "mods.compat"
    }
    fn order(&self) -> u16 {
        order::MODS_COMPAT
    }
    fn modifies_game_files(&self) -> bool {
        true
    }
    async fn run(&self, ctx: &PreflightCtx) -> Result<StepOutcome, ErrorPayload> {
        let Some(svc) = self.0.upgrade() else { return Ok(StepOutcome::Skipped("mods section not running".into())) };
        let hint = ctx.server();
        let level = hint.pure_level.unwrap_or(0);
        let report = svc.compat(level, hint.server_key.as_deref())?;
        if report.blocked.is_empty() {
            svc.emit_active();
            return Ok(StepOutcome::Ok(Some(format!("{} mods allowed (pureLevel {level})", report.allowed.len()))));
        }
        let ids: Vec<String> = report.blocked.iter().map(|b| b.mod_id.clone()).collect();
        ctx.set("mods.blocked", serde_json::json!(ids));
        let n = svc.session_disable(&ids, CtxCapture(ctx, "mods.compat")).await?;
        let names = report.blocked.iter().map(|b| b.name.as_str()).collect::<Vec<_>>().join(", ");
        Ok(StepOutcome::Warning(format!("{n} mods disabled for this session (pureLevel {level}): {names}")))
    }
    async fn rollback(&self, _ctx: &PreflightCtx) -> Result<(), ErrorPayload> {
        // Core restores the captured files; the in-memory "temporarily disabled" set follows.
        if let Some(svc) = self.0.upgrade() {
            svc.session_restored();
        }
        Ok(())
    }
}

/// Step 5 (50): the profile bound to this server (or passed as `profile_id` in the context).
pub struct ProfileStep(pub Weak<ModsService>);

#[async_trait]
impl PreflightStep for ProfileStep {
    fn id(&self) -> &str {
        "mods.profile"
    }
    fn order(&self) -> u16 {
        order::PROFILE
    }
    fn modifies_game_files(&self) -> bool {
        true
    }
    async fn run(&self, ctx: &PreflightCtx) -> Result<StepOutcome, ErrorPayload> {
        let Some(svc) = self.0.upgrade() else { return Ok(StepOutcome::Skipped("mods section not running".into())) };
        let wanted = ctx.get("profile_id").and_then(|v| v.as_str().map(str::to_string)).or_else(|| svc.profile_for(ctx.server().server_key.as_deref()));
        let Some(id) = wanted else { return Ok(StepOutcome::Skipped("no profile for this server".into())) };
        if svc.get_settings().active_profile.as_deref() == Some(id.as_str()) {
            return Ok(StepOutcome::Ok(Some(format!("profile {id} already active"))));
        }
        let p = svc.profile_activate(&id).await?;
        Ok(StepOutcome::Ok(Some(format!("profile {} activated", p.name))))
    }
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("l911-mods")
        .invoke_handler(ipc::<R>().invoke_handler())
        .setup(|app, _api| {
            let Some(core) = app.try_core() else {
                tracing::error!("l911-mods: core is not managed; section disabled");
                return Ok(());
            };
            // Reuse the files section's sidecar (one process, keys loaded once).
            let sidecar = match app.try_state::<l911_files::FilesState>() {
                Some(f) => f.sidecar.clone(),
                None => {
                    let s = l911_files::sidecar::Sidecar::new(l911_files::sidecar::SidecarConfig {
                        keys_cache: Some(core.dirs.cache.join("gtaformats")),
                        ..Default::default()
                    });
                    if let Ok(p) = core.paths() {
                        s.set_gta_path(p.gta_path.clone().filter(|_| p.gta_path_valid));
                    }
                    s
                }
            };
            let handle = app.clone();
            let emit: service::Emit = Box::new(move |ev, payload| {
                let _ = handle.emit(ev, payload);
            });
            let svc = ModsService::new(core.clone(), Arc::new(archive::SidecarArchives { sidecar }), emit)?;
            core.preflight.register(Arc::new(CompatStep(Arc::downgrade(&svc))));
            core.preflight.register(Arc::new(ProfileStep(Arc::downgrade(&svc))));
            app.manage(svc.clone());
            let mut rx = core.events.subscribe();
            let weak = Arc::downgrade(&svc);
            tauri::async_runtime::spawn(async move {
                use tokio::sync::broadcast::error::RecvError;
                loop {
                    let ev = match rx.recv().await {
                        Ok(ev) => ev,
                        Err(RecvError::Lagged(_)) => continue,
                        Err(RecvError::Closed) => break,
                    };
                    let Some(svc) = weak.upgrade() else { break };
                    match ev {
                        CoreEvent::FiveMUpdated { .. } => {
                            if let Err(e) = svc.reapply_citizen().await {
                                tracing::warn!(%e, "mods: re-apply after FiveM update failed");
                            }
                        }
                        CoreEvent::GameExited { .. } => svc.session_restored(),
                        // Repair's full reset / its undo (docs/requests/repair.md): re-sync from disk.
                        CoreEvent::ModChanged { mod_id, kind, backup_id } if mod_id == "*" => {
                            if let Err(e) = svc.resync(kind, backup_id).await {
                                tracing::warn!(%e, "mods: re-sync after Repair reset failed");
                            }
                        }
                        _ => {}
                    }
                }
            });
            Ok(())
        })
        .build()
}

#[cfg(test)]
mod ipc_bindings {
    #[test]
    fn ipc_bindings_up_to_date() {
        let target = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/features/mods/ipc.gen.ts");
        let tmp = tempfile::tempdir().unwrap();
        let fresh = tmp.path().join("ipc.gen.ts");
        super::ipc::<tauri::test::MockRuntime>()
            .export(
                specta_typescript::Typescript::default().header("// @generated — L911_WRITE_BINDINGS=1 cargo test -p l911-mods ipc_bindings\n"),
                &fresh,
            )
            .unwrap();
        let fresh = std::fs::read_to_string(fresh).unwrap().replace("\r\n", "\n");
        if std::env::var_os("L911_WRITE_BINDINGS").is_some() {
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            std::fs::write(&target, &fresh).unwrap();
        } else {
            let old = std::fs::read_to_string(&target).unwrap_or_default().replace("\r\n", "\n");
            assert!(old == fresh, "stale bindings: L911_WRITE_BINDINGS=1 cargo test -p l911-mods ipc_bindings");
        }
    }
}
