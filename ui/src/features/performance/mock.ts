import type { PerfApi } from "./api";
import type {
  AutoTuneView,
  BenchmarkEvent,
  BenchmarkReport,
  BenchmarkRow,
  LiveSample,
  LiveState,
  PerfSettings,
  TweakInfo,
  TweakKind,
  TweakLevel,
} from "./ipc.gen";
import { frameStats } from "./stats";

/**
 * Browser-only stand-in for `l911-perf` (Vite dev, Playwright screenshots).
 * Numbers are synthetic but shaped like a real RTX 4060 Laptop session.
 */

// Deterministic noise so screenshots are stable.
function rng(seed: number) {
  let s = seed >>> 0;
  return () => {
    s = (s * 1664525 + 1013904223) >>> 0;
    return s / 4294967296;
  };
}

const VRAM_TOTAL = 8188;

function synthSecond(rand: () => number, at: number, base: number): LiveSample {
  const frametimes: number[] = [];
  let t = 0;
  while (t < 1000) {
    let ft = base + (rand() - 0.5) * 1.6;
    if (rand() < 0.004) ft += 4 + rand() * 9; // stutter
    frametimes.push(Math.round(ft * 100) / 100);
    t += ft;
  }
  const s = frameStats(frametimes);
  return {
    at,
    fps: s.avgFps,
    low1: s.low1,
    low01: s.low01,
    frametime_ms: s.frametimeAvg,
    frametime_p99_ms: s.p99,
    frames: frametimes.length,
    frametimes,
    capturing: true,
    sensors: {
      gpu_temp: 71 + Math.round(rand() * 2),
      gpu_util: 93 + Math.round(rand() * 5),
      gpu_power_w: 78 + Math.round(rand() * 6),
      gpu_clock_mhz: 2370,
      mem_clock_mhz: 8001,
      vram_used_mb: 5480 + Math.round(rand() * 40),
      vram_total_mb: VRAM_TOTAL,
      cpu_util: 47 + Math.round(rand() * 8),
      cpu_temp: null,
      ram_used_mb: 10650 + Math.round(rand() * 60),
      ram_total_mb: 16084,
    },
  };
}

const META: [string, TweakLevel, TweakKind, boolean][] = [
  ["game.preset_low", "game_settings", "persistent", false],
  ["game.preset_medium", "game_settings", "persistent", false],
  ["game.preset_high", "game_settings", "persistent", false],
  ["game.preset_ultra", "game_settings", "persistent", false],
  ["game.vram_guard", "game_settings", "persistent", false],
  ["data.light_effects", "game_data", "persistent", false],
  ["win.power_plan", "windows", "session", true],
  ["win.game_mode", "windows", "persistent", false],
  ["win.hags", "windows", "notice", true],
  ["win.standby_purge", "windows", "session", true],
  ["proc.priority", "process", "session", true],
  ["proc.close_apps", "process", "session", false],
  ["nv.profile", "driver", "session", true],
];

function initialTweaks(): TweakInfo[] {
  return META.map(([id, level, kind, needs_admin]) => ({
    id,
    level,
    kind,
    needs_admin,
    revert: kind === "notice" ? "notice_only" : kind === "session" ? "previous_value" : "backup",
    available: id !== "nv.profile",
    detail:
      id === "nv.profile"
        ? "NVIDIA profile tweak is disabled in this build: NvAPI driver-settings writes are not documented well enough to revert exactly."
        : id === "win.hags"
          ? "On (HwSchMode = 2)"
          : id === "game.vram_guard"
            ? "estimate 66 % of 8188 MB"
            : null,
    applied: id === "win.game_mode" || id === "win.hags" || id === "game.preset_high" || id === "win.power_plan",
    enabled: id === "win.standby_purge" || id === "proc.priority",
    fps_before: id === "game.preset_high" ? 84.2 : null,
    fps_after: id === "game.preset_high" ? 93.1 : null,
  }));
}

function bench(id: number, label: string, at: number, base: number, seed: number): BenchmarkRow {
  const rand = rng(seed);
  const fts: number[] = [];
  const fps: number[] = [];
  const per: number[] = [];
  for (let s = 0; s < 60; s++) {
    const sec = synthSecond(rand, at + s * 1000, base + Math.sin(s / 7) * 0.6);
    fts.push(...(sec.frametimes as number[]));
    fps.push(Math.round((sec.fps ?? 0) * 10) / 10);
    per.push(Math.round((sec.frametime_ms ?? 0) * 100) / 100);
  }
  const s = frameStats(fts);
  return {
    id,
    at,
    label,
    server_key: "mock-desert-line",
    profile_id: null,
    avg_fps: s.avgFps,
    low1: s.low1,
    low01: s.low01,
    frametime_p99: s.p99,
    samples: {
      fps,
      frametime_ms: per,
      duration_s: 60,
      scene: "Legion Square",
      gpu_temp_max: 74,
      vram_max_mb: 5530,
      stats: {
        frames: fts.length,
        avg_fps: s.avgFps,
        low1: s.low1,
        low01: s.low01,
        frametime_avg_ms: s.frametimeAvg,
        frametime_p99_ms: s.p99,
        frametime_stddev_ms: s.stddev,
      },
    },
  };
}

const pct = (a: number | null, b: number | null) => (a && b ? ((b - a) / a) * 100 : null);

export function createMockPerf(): PerfApi {
  const now = Date.now();
  const rand = rng(911);
  const history: LiveSample[] = [];
  for (let i = 30; i > 0; i--) history.push(synthSecond(rand, now - i * 1000, 10.6));
  let tweaks = initialTweaks();
  const runs: BenchmarkRow[] = [
    bench(1, "Preset Ultra", now - 26 * 60_000, 11.9, 7),
    bench(2, "Preset High", now - 12 * 60_000, 10.7, 8),
  ];
  let settings: PerfSettings = {
    session_tweaks: ["win.standby_purge", "proc.priority"],
    close_apps: ["Discord.exe"],
    relaunch_closed_apps: true,
    auto_live: true,
    overlay_auto: false,
    hotkey_overlay: "Ctrl+Shift+F10",
    hotkey_benchmark: "Ctrl+Shift+F11",
    benchmark_scene: "Legion Square",
    fair_window_minutes: 120,
    autotune_target_low1: 60,
  };
  let autotune: AutoTuneView | null = null;
  const sampleSubs = new Set<(s: LiveSample) => void>();
  const benchSubs = new Set<(e: BenchmarkEvent) => void>();
  const tweakSubs = new Set<() => void>();
  const atSubs = new Set<(v: AutoTuneView | null) => void>();
  let running = true;
  let overlay = false;

  setInterval(() => {
    if (!running) return;
    const s = synthSecond(rand, Date.now(), 10.6 + Math.sin(Date.now() / 9000) * 0.5);
    history.push(s);
    if (history.length > 120) history.shift();
    sampleSubs.forEach((cb) => cb(s));
  }, 1000);

  const state = (): LiveState => ({
    running,
    game_running: true,
    capture: { capturing: running, process_name: "FiveM_b3258_GTAProcess.exe", error: null },
    history: [...history],
  });

  const report = (id: number): BenchmarkReport => {
    const b = runs.find((r) => r.id === id) ?? runs[runs.length - 1];
    const baseline = runs.filter((r) => r.id < b.id).pop() ?? null;
    if (!baseline) return { benchmark: b, baseline: null, comparison: null };
    const p = pct(baseline.avg_fps, b.avg_fps) ?? 0;
    return {
      benchmark: b,
      baseline,
      comparison: {
        before_id: baseline.id,
        after_id: b.id,
        fair: true,
        reasons: [],
        avg_fps_pct: p,
        low1_pct: pct(baseline.low1, b.low1),
        low01_pct: pct(baseline.low01, b.low01),
        verdict: Math.abs(p) < 3 ? "no_difference" : p > 0 ? "better" : "worse",
      },
    };
  };

  const set = (id: string, applied: boolean) => {
    tweaks = tweaks.map((t) => {
      if (t.id !== id) {
        if (applied && id.startsWith("game.preset_") && t.id.startsWith("game.preset_")) return { ...t, applied: false };
        return t;
      }
      return t.kind === "session" ? { ...t, enabled: applied } : { ...t, applied };
    });
    tweakSubs.forEach((cb) => cb());
    return Promise.resolve(tweaks);
  };

  return {
    liveState: async () => state(),
    liveStart: async () => ((running = true), state()),
    liveStop: async () => ((running = false), state()),
    onSample: async (cb) => (sampleSubs.add(cb), () => sampleSubs.delete(cb)),
    benchmarkStart: async (label) => {
      const l = label ?? settings.benchmark_scene ?? "";
      let elapsed = 0;
      const id = setInterval(() => {
        elapsed += 1;
        benchSubs.forEach((cb) => cb({ state: "running", label: l, elapsed_s: elapsed, total_s: 60, fps: history.at(-1)?.fps ?? null }));
        if (elapsed >= 60) {
          clearInterval(id);
          const row = bench(runs.length + 1, l, Date.now(), 10.6, runs.length + 20);
          runs.push(row);
          benchSubs.forEach((cb) => cb({ state: "done", id: row.id }));
        }
      }, 1000);
    },
    benchmarkResult: async (id) => report(id),
    benchmarks: async (limit) => [...runs].reverse().slice(0, limit ?? 20),
    onBenchmark: async (cb) => (benchSubs.add(cb), () => benchSubs.delete(cb)),
    tweaks: async () => tweaks,
    tweakApply: (id) => {
      if (id === "nv.profile") return Promise.reject({ code: "core.not_implemented", message_key: "", detail: null });
      if (id === "win.hags") return Promise.reject({ code: "perf.unavailable", message_key: "", detail: null });
      return set(id, true);
    },
    tweakRevert: (id) => set(id, false),
    revertAll: async () => {
      const reverted = tweaks.filter((t) => t.kind !== "notice" && (t.applied || t.enabled)).map((t) => t.id);
      tweaks = tweaks.map((t) => (t.kind === "notice" ? t : { ...t, applied: false, enabled: false }));
      tweakSubs.forEach((cb) => cb());
      return { reverted, failed: [] };
    },
    onTweaks: async (cb) => (tweakSubs.add(cb), () => tweakSubs.delete(cb)),
    autotuneStart: async () => {
      autotune = {
        scene: settings.benchmark_scene ?? "",
        instruction: "measure",
        tune: {
          target_low1: settings.autotune_target_low1 ?? 60,
          phase: "measure",
          target_reached: false,
          best: null,
          steps: [
            { config: { TextureQuality: 2, ShadowQuality: 2, GrassQuality: 3 }, changed: null, measured: { benchmark_id: 1, avg_fps: 84.2, low1: 52.4 } },
            { config: { TextureQuality: 2, ShadowQuality: 2, GrassQuality: 1 }, changed: ["GrassQuality", 3, 1], measured: null },
          ],
        },
      };
      atSubs.forEach((cb) => cb(autotune));
      return autotune;
    },
    autotuneNext: async () => autotune!,
    autotuneCancel: async () => {
      autotune = null;
      atSubs.forEach((cb) => cb(null));
    },
    autotuneState: async () => autotune,
    onAutotune: async (cb) => (atSubs.add(cb), () => atSubs.delete(cb)),
    overlayToggle: async () => (overlay = !overlay),
    gpuInfo: async () => ({
      name: "NVIDIA GeForce RTX 4060 Laptop GPU",
      vendor: "NVIDIA",
      driver: "621.47",
      vram_total_mb: VRAM_TOTAL,
      power_limit_w: null,
      nvml: true,
      cpu_name: "13th Gen Intel(R) Core(TM) i7-13620H",
      ram_total_mb: 16084,
    }),
    vramEstimate: async () => ({
      total_mb: 5410,
      raw_mb: 5010,
      factor: 1.08,
      budget_mb: VRAM_TOTAL,
      usage_pct: 66.1,
      parts: [
        { key: "base", mb: 600 },
        { key: "TextureQuality", mb: 2100 },
        { key: "ShadowQuality", mb: 780 },
      ],
    }),
    settings: async () => settings,
    saveSettings: async (s) => (settings = s),
  };
}
