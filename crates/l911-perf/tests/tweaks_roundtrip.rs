//! SYSTEM.md 2.6 test: every tweak — apply → revert → the state is exactly as before.

mod common;

use common::*;
use l911_core::events::CoreEvent;
use l911_perf::session;
use l911_perf::system::{OVERLAY_BEST_PERFORMANCE, SCHEME_HIGH};
use l911_perf::tweaks::{self, GAME_MODE_KEY, GAME_MODE_VALUE};

fn info(env: &Env, id: &str) -> tweaks::TweakInfo {
    env.svc.tweaks().unwrap().into_iter().find(|t| t.id == id).unwrap()
}

#[tokio::test]
async fn every_tweak_is_listed_once() {
    let env = env();
    let list = env.svc.tweaks().unwrap();
    let ids: Vec<&str> = list.iter().map(|t| t.id.as_str()).collect();
    for id in tweaks::ALL.iter().map(|m| m.id) {
        assert_eq!(ids.iter().filter(|i| **i == id).count(), 1, "{id}");
    }
    assert_eq!(list.len(), 13);
}

#[tokio::test]
async fn presets_apply_and_revert_byte_exact() {
    let env = env();
    let before = env.snapshot();
    for id in ["game.preset_low", "game.preset_medium", "game.preset_high", "game.preset_ultra"] {
        env.svc.tweak_apply(id).await.unwrap();
        assert!(info(&env, id).applied, "{id} applied");
        assert_ne!(env.snapshot().gta, before.gta, "{id} changed the file");
        env.svc.tweak_revert(id).await.unwrap();
        assert!(!info(&env, id).applied, "{id} no longer applied");
        assert_eq!(env.snapshot(), before, "{id} reverted exactly");
    }
    // Presets exclude each other; reverting the last one still returns to the original.
    env.svc.tweak_apply("game.preset_low").await.unwrap();
    env.svc.tweak_apply("game.preset_high").await.unwrap();
    assert!(!info(&env, "game.preset_low").applied);
    env.svc.tweak_revert("game.preset_high").await.unwrap();
    assert_eq!(env.snapshot(), before);
    // A backup was taken before each write.
    assert!(!env.core.backups.list(Some(&env.gta)).unwrap().is_empty());
}

#[tokio::test]
async fn file_tweaks_refuse_while_fivem_runs() {
    let env = env();
    env.start_game();
    let e = env.svc.tweak_apply("game.preset_low").await.unwrap_err();
    assert_eq!(e.code(), "core.game_running");
    env.stop_game();
}

#[tokio::test]
async fn vram_guard_lowers_until_it_fits_and_reverts() {
    let env = env_with_vram(3000);
    env.svc.tweak_apply("game.preset_ultra").await.unwrap(); // ultra fitted to 3 GB already lowers textures
    let ultra = env.snapshot();
    // Push textures back up by hand (user edit), then the guard brings them down.
    let text = std::fs::read_to_string(&env.gta).unwrap().replace("<TextureQuality value=\"0\" />", "<TextureQuality value=\"2\" />").replace("<MSAA value=\"0\" />", "<MSAA value=\"8\" />");
    std::fs::write(&env.gta, &text).unwrap();
    let edited = env.snapshot();
    assert_ne!(edited, ultra);
    let est_before = env.svc.vram_estimate().unwrap();
    assert!(est_before.usage_pct.unwrap() > 90.0, "{est_before:?}");
    env.svc.tweak_apply("game.vram_guard").await.unwrap();
    assert!(info(&env, "game.vram_guard").applied);
    assert!(env.svc.vram_estimate().unwrap().usage_pct.unwrap() <= 90.0);
    env.svc.tweak_revert("game.vram_guard").await.unwrap();
    assert_eq!(env.snapshot(), edited, "guard reverted to the user's values");
}

#[tokio::test]
async fn light_effects_apply_and_revert() {
    let env = env();
    let before = env.snapshot();
    env.svc.tweak_apply("data.light_effects").await.unwrap();
    let changed = std::fs::read_to_string(&env.visual).unwrap();
    assert!(changed.contains("car.headlight.volume.intensityScale\t0.5000"), "{changed}");
    assert!(changed.contains("Tonemapping.bright.filmic.A\t\t0.22"), "other keys untouched");
    assert!(info(&env, "data.light_effects").applied);
    env.svc.tweak_revert("data.light_effects").await.unwrap();
    assert_eq!(env.snapshot(), before);
    // Without an override file the tweak is unavailable, not broken.
    std::fs::remove_file(&env.visual).unwrap();
    let i = info(&env, "data.light_effects");
    assert!(!i.available && i.detail.unwrap().contains("visualsettings.dat"));
}

#[tokio::test]
async fn game_mode_restores_value_or_absence() {
    let env = env();
    // Absent → applied (1) → reverted to absent.
    let before = env.snapshot();
    env.svc.tweak_apply("win.game_mode").await.unwrap();
    assert_eq!(env.sys.m().registry.get(&(GAME_MODE_KEY.into(), GAME_MODE_VALUE.into())), Some(&1));
    env.svc.tweak_revert("win.game_mode").await.unwrap();
    assert_eq!(env.snapshot(), before);
    // Explicit 0 → 1 → 0.
    env.sys.m().registry.insert((GAME_MODE_KEY.into(), GAME_MODE_VALUE.into()), 0);
    assert!(!info(&env, "win.game_mode").applied);
    let before = env.snapshot();
    env.svc.tweak_apply("win.game_mode").await.unwrap();
    assert!(info(&env, "win.game_mode").applied);
    env.svc.tweak_revert("win.game_mode").await.unwrap();
    assert_eq!(env.snapshot(), before);
}

#[tokio::test]
async fn session_tweaks_apply_now_while_playing_and_revert() {
    let env = env();
    env.svc.core.settings.update::<l911_perf::settings::PerfSettings>(|s| s.close_apps = vec!["Discord.exe".into(), "explorer.exe".into()]).unwrap();
    env.start_game();
    let before = env.snapshot();
    for id in ["win.power_plan", "win.standby_purge", "proc.priority", "proc.close_apps"] {
        env.svc.tweak_apply(id).await.unwrap();
        let i = info(&env, id);
        assert!(i.enabled, "{id} enabled");
        let now = env.snapshot();
        match id {
            "win.power_plan" => assert_eq!(now.scheme, SCHEME_HIGH),
            "win.standby_purge" => assert!(now.standby_running && env.sys.m().purges >= 1),
            "proc.priority" => assert_eq!(now.priorities.len(), 1),
            "proc.close_apps" => {
                assert!(!now.procs.contains(&"Discord.exe".to_string()));
                assert!(now.procs.contains(&"explorer.exe".to_string()), "deny-listed apps are never closed");
            }
            _ => unreachable!(),
        }
        env.svc.tweak_revert(id).await.unwrap();
        assert!(!info(&env, id).enabled);
        assert_eq!(env.snapshot(), before, "{id} reverted");
        // Relaunch is a new process of the same app.
        if id == "proc.close_apps" {
            assert_eq!(env.sys.m().started.len(), 1);
        }
    }
    assert!(env.core.journal.pending().is_empty(), "journal clean");
    env.stop_game();
}

#[tokio::test]
async fn play_session_is_journaled_and_reverted_by_core() {
    let env = env();
    for id in ["win.power_plan", "win.standby_purge"] {
        env.svc.tweak_apply(id).await.unwrap(); // game not running: only enabled
    }
    let before = env.snapshot();
    assert_eq!(before.scheme, l911_perf::system::SCHEME_BALANCED, "enabling does not apply");
    let outcome = session::run_session_tweaks(&env.svc, "pf-test").await.unwrap();
    assert!(matches!(outcome, l911_core::StepOutcome::Ok(_)), "{outcome:?}");
    assert_eq!(env.snapshot().scheme, SCHEME_HIGH);
    assert_eq!(env.core.journal.pending().len(), 2);
    // What core does after GameExited (or on the next start after a crash).
    let rep = env.core.journal.revert_scope("pf-test").await;
    assert!(rep.failed.is_empty(), "{rep:?}");
    assert_eq!(env.snapshot(), before);
}

#[tokio::test]
async fn game_exit_reverts_manual_session_tweaks_and_priority() {
    let env = env();
    env.svc.tweak_apply("proc.priority").await.unwrap();
    let before = env.snapshot();
    env.start_game();
    env.svc.on_event(&CoreEvent::GameStarted { pid: GAME_PID, build: Some(3258), at: 0 }).await;
    assert_eq!(env.snapshot().priorities.len(), 1, "priority set when the game starts");
    env.svc.tweak_apply("win.power_plan").await.unwrap();
    assert_eq!(env.snapshot().scheme, SCHEME_HIGH);
    env.stop_game();
    env.svc.on_event(&CoreEvent::GameExited { pid: GAME_PID, exit_code: Some(0), duration_s: 10, at: 0 }).await;
    let after = env.snapshot();
    assert_eq!(after.scheme, before.scheme);
    assert!(after.priorities.is_empty());
    assert!(env.core.journal.pending().is_empty());
}

#[tokio::test]
async fn power_plan_is_a_noop_on_best_performance_mode() {
    let env = env();
    env.sys.m().overlay = Some(OVERLAY_BEST_PERFORMANCE.into());
    let i = info(&env, "win.power_plan");
    assert!(i.applied && i.available);
    env.start_game();
    let before = env.snapshot();
    env.svc.tweak_apply("win.power_plan").await.unwrap();
    assert_eq!(env.snapshot(), before, "nothing switched");
    env.svc.tweak_revert("win.power_plan").await.unwrap();
    assert_eq!(env.snapshot(), before);
    env.stop_game();
}

#[tokio::test]
async fn helper_denied_leaves_nothing_half_done() {
    let env = env();
    env.sys.m().admin_denied = true;
    env.start_game();
    let before = env.snapshot();
    assert!(env.svc.tweak_apply("win.power_plan").await.is_err());
    assert_eq!(env.snapshot(), before);
    assert!(env.core.journal.pending().is_empty(), "failed apply leaves no journal entry");
    env.stop_game();
}

#[tokio::test]
async fn hags_and_nvidia_are_reported_not_changed() {
    let env = env();
    let before = env.snapshot();
    let h = info(&env, "win.hags");
    assert!(h.applied && h.available);
    assert!(env.svc.tweak_apply("win.hags").await.is_err());
    let nv = info(&env, "nv.profile");
    assert!(!nv.available);
    assert!(nv.detail.unwrap().contains("disabled in this build"));
    assert!(env.svc.tweak_apply("nv.profile").await.is_err());
    assert_eq!(env.snapshot(), before);
}

#[tokio::test]
async fn revert_all_puts_everything_back() {
    let env = env();
    env.svc.core.settings.update::<l911_perf::settings::PerfSettings>(|s| s.close_apps = vec!["Discord.exe".into()]).unwrap();
    env.sys.m().registry.insert((GAME_MODE_KEY.into(), GAME_MODE_VALUE.into()), 0);
    let before = env.snapshot();
    env.svc.tweak_apply("game.preset_high").await.unwrap();
    env.svc.tweak_apply("data.light_effects").await.unwrap();
    env.svc.tweak_apply("win.game_mode").await.unwrap();
    env.start_game();
    for id in ["win.power_plan", "win.standby_purge", "proc.priority", "proc.close_apps"] {
        env.svc.tweak_apply(id).await.unwrap();
    }
    env.stop_game();
    // Files can only be restored with the game closed; session tweaks were already undone by the exit
    // handler in the real app — here revert_all does both.
    let rep = env.svc.revert_all().await.unwrap();
    assert!(rep.failed.is_empty(), "{rep:?}");
    let mut after = env.snapshot();
    // close_apps relaunched Discord as a new process (same name).
    after.procs.sort();
    assert_eq!(after, before);
    assert!(env.svc.settings().session_tweaks.is_empty());
    assert!(env.svc.tweaks().unwrap().iter().all(|t| !t.enabled));
}
