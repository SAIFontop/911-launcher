//! Live loop → PerfSample on the bus; benchmark storage, fair comparison, tweak linkage; auto-tune
//! through the service with fake measurements; VRAM learning.

mod common;

use common::*;
use l911_core::events::CoreEvent;
use l911_perf::autotune::Phase;
use l911_perf::benchmark::Verdict;
use l911_perf::live::feed_lines;
use l911_perf::presentmon::{CsvParser, Frame};
use l911_perf::service::AutoTuneInstruction;

fn frames(fps: f64, seconds: u32) -> Vec<Frame> {
    let ft = 1000.0 / fps;
    let n = (fps * seconds as f64) as usize;
    (0..n).map(|i| Frame { t_ms: i as f64 * ft, frametime_ms: ft }).collect()
}

#[tokio::test]
async fn tick_publishes_perf_sample_only_with_frames() {
    let env = env();
    let mut rx = env.core.events.subscribe();
    let s = env.svc.tick_once();
    assert_eq!(s.fps, None);
    assert_eq!(s.sensors.gpu_temp, Some(70.0));
    assert!(rx.try_recv().is_err(), "no PerfSample without frames");
    let mut p = CsvParser::new(Some(GAME));
    let mut csv = String::from("Application,SwapChainAddress,TimeInMs,MsBetweenPresents\n");
    for i in 0..60 {
        csv.push_str(&format!("{GAME},0x1,{},16.0\n", i * 16));
    }
    feed_lines(&mut p, &env.svc.live.sink, &csv);
    // The servers section measured the connected server just now (core.ping).
    env.core.ping.set(Some(37), l911_core::now_ms());
    let s = env.svc.tick_once();
    assert_eq!(s.frames, 60);
    assert!((s.fps.unwrap() - 62.5).abs() < 1e-3);
    match rx.try_recv().unwrap() {
        CoreEvent::PerfSample { fps, vram_mb, vram_total_mb, ping_ms, gpu_temp, .. } => {
            assert!((fps - 62.5).abs() < 1e-3);
            assert_eq!(vram_mb, Some(3000));
            assert!(vram_total_mb.is_some_and(|t| t > 3000), "total VRAM from NVML: {vram_total_mb:?}");
            assert_eq!(ping_ms, Some(37));
            assert_eq!(gpu_temp, Some(70.0));
        }
        e => panic!("{e:?}"),
    }
    assert!(env.events.lock().unwrap().iter().any(|(n, _)| n == "perf://sample"));
    assert_eq!(env.svc.live_state().history.len(), 2);
}

#[tokio::test]
async fn benchmark_compare_and_tweak_link() {
    let env = env();
    env.svc.on_event(&CoreEvent::ServerConnected {
        endpoint: "1.2.3.4:30120".into(),
        endpoint_kind: l911_core::events::EndpointKind::Direct,
        server_key: Some("srv".into()),
        server_name: None,
        build: None,
        pure_level: None,
        at: 0,
    })
    .await;
    let start = l911_core::now_ms();
    let a = env.svc.finish_benchmark("before", start, &frames(80.0, 60)).unwrap();
    env.svc.tweak_apply("win.game_mode").await.unwrap();
    let mut rx = env.core.events.subscribe();
    let b = env.svc.finish_benchmark("after", start, &frames(90.0, 60)).unwrap();
    let r = env.svc.benchmark_result(b).unwrap();
    assert_eq!(r.baseline.as_ref().map(|x| x.id), Some(a));
    let c = r.comparison.unwrap();
    assert!(c.fair, "{c:?}");
    assert_eq!(c.verdict, Verdict::Better);
    assert!((c.avg_fps_pct.unwrap() - 12.5).abs() < 0.1);
    // The tweak applied between the two runs gets its before/after.
    match rx.try_recv().unwrap() {
        CoreEvent::TweakChanged { tweak_id, fps_before, fps_after, .. } => {
            assert_eq!(tweak_id, "win.game_mode");
            assert!((fps_before.unwrap() - 80.0).abs() < 0.01);
            assert!((fps_after.unwrap() - 90.0).abs() < 0.01);
        }
        e => panic!("{e:?}"),
    }
    let t = env.svc.tweaks().unwrap().into_iter().find(|t| t.id == "win.game_mode").unwrap();
    assert!((t.fps_after.unwrap() - 90.0).abs() < 0.01);
    // Same numbers ±2 % → no difference.
    let c2 = env.svc.finish_benchmark("again", start, &frames(91.0, 60)).unwrap();
    assert_eq!(env.svc.benchmark_result(c2).unwrap().comparison.unwrap().verdict, Verdict::NoDifference);
    // Too few frames → refused.
    assert!(env.svc.finish_benchmark("empty", start, &frames(1.0, 60)).is_err());
    // Benchmark needs the running game with frames.
    assert!(env.svc.benchmark_start("x").is_err());
}

#[tokio::test]
async fn autotune_guided_flow_on_fake_measurements() {
    let env = env();
    let original = std::fs::read(&env.gta).unwrap();
    let v = env.svc.autotune_start().await.unwrap();
    assert_eq!(v.instruction, AutoTuneInstruction::Measure, "config written, go measure");
    assert_ne!(std::fs::read(&env.gta).unwrap(), original, "start preset (High for 8 GB) written");
    let start = l911_core::now_ms();
    // First run misses the 60 FPS 1 % low target → one setting lowered and written.
    env.svc.finish_benchmark("tune-1", start, &frames(50.0, 60)).unwrap();
    let v = env.svc.autotune_next(None).await.unwrap();
    assert_eq!(v.tune.steps.len(), 2);
    let (key, _, _) = v.tune.steps[1].changed.clone().unwrap();
    let text = std::fs::read_to_string(&env.gta).unwrap();
    let s = l911_perf::gta_settings::GtaSettings::parse(&text);
    assert_eq!(s.get_f64(&key), Some(v.tune.steps[1].config[&key]), "lowered setting on disk");
    // Game running → the next write waits for the exit.
    env.start_game();
    env.svc.finish_benchmark("tune-2", start, &frames(75.0, 60)).unwrap();
    let v = env.svc.autotune_view().unwrap();
    assert_eq!(v.tune.phase, Phase::Done);
    assert!(v.tune.target_reached);
    assert_eq!(v.tune.best, Some(1));
    env.stop_game();
    env.svc.on_event(&CoreEvent::GameExited { pid: GAME_PID, exit_code: Some(0), duration_s: 30, at: 0 }).await;
    let auto: l911_perf::service::AutoProfile = env.core.settings.load().unwrap_or_default();
    assert_eq!(auto.values, v.tune.steps[1].config, "saved as the Auto profile");
    // Cancel puts the values from before that run back.
    let original = std::fs::read(&env.gta).unwrap();
    env.svc.autotune_start().await.unwrap();
    assert_ne!(std::fs::read(&env.gta).unwrap(), original);
    env.svc.autotune_cancel().await.unwrap();
    let back = l911_perf::gta_settings::GtaSettings::parse(&std::fs::read_to_string(&env.gta).unwrap());
    let orig = l911_perf::gta_settings::GtaSettings::parse(&String::from_utf8(original).unwrap());
    for (k, _, _) in l911_perf::autotune::KNOBS {
        assert_eq!(back.values.get(*k), orig.values.get(*k), "{k}");
    }
}

#[tokio::test]
async fn vram_learns_from_real_readings() {
    let env = env();
    let raw = env.svc.vram_estimate().unwrap().raw_mb;
    assert_eq!(env.svc.vram_factor(), 1.0);
    // Baseline 3000 MB before the game, peak reading 3000 + 1.2 × estimate while playing.
    env.svc.tick_once();
    env.start_game();
    env.svc.on_event(&CoreEvent::GameStarted { pid: GAME_PID, build: Some(3258), at: 0 }).await;
    env.svc.live_stop().await;
    env.set_vram_used(3000 + (raw as f64 * 1.2) as u32);
    env.svc.tick_once();
    env.stop_game();
    env.svc.on_event(&CoreEvent::GameExited { pid: GAME_PID, exit_code: Some(0), duration_s: 600, at: 0 }).await;
    assert!((env.svc.vram_factor() - 1.2).abs() < 0.01, "{}", env.svc.vram_factor());
    let e = env.svc.vram_estimate().unwrap();
    assert_eq!(e.total_mb, (raw as f64 * env.svc.vram_factor()).round() as u32);
}
