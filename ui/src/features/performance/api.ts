import { listen } from "@tauri-apps/api/event";
import { isTauri } from "@/app/window";
import { commands as core } from "@/lib/ipc/core.gen";
import {
  commands,
  type AutoTuneView,
  type BenchmarkEvent,
  type BenchmarkReport,
  type BenchmarkRow,
  type GpuInfo,
  type LiveSample,
  type LiveState,
  type PerfSettings,
  type RevertAllReport,
  type TweakInfo,
  type VramEstimate,
} from "./ipc.gen";
import { createMockPerf } from "./mock";

/** Event names emitted by `l911-perf` (crates/l911-perf/src/service.rs). */
export const EV = {
  sample: "perf://sample",
  benchmark: "perf://benchmark",
  tweaks: "perf://tweaks",
  autotune: "perf://autotune",
} as const;

type Unlisten = () => void;

/** Everything the Performance page and the overlay need. Real = Tauri IPC; browser = mock. */
export interface PerfApi {
  liveState(): Promise<LiveState>;
  liveStart(): Promise<LiveState>;
  liveStop(): Promise<LiveState>;
  onSample(cb: (s: LiveSample) => void): Promise<Unlisten>;
  benchmarkStart(label: string | null): Promise<void>;
  benchmarkResult(id: number): Promise<BenchmarkReport>;
  benchmarks(limit: number | null): Promise<BenchmarkRow[]>;
  onBenchmark(cb: (e: BenchmarkEvent) => void): Promise<Unlisten>;
  tweaks(): Promise<TweakInfo[]>;
  tweakApply(id: string): Promise<TweakInfo[]>;
  tweakRevert(id: string): Promise<TweakInfo[]>;
  revertAll(): Promise<RevertAllReport>;
  onTweaks(cb: () => void): Promise<Unlisten>;
  autotuneStart(): Promise<AutoTuneView>;
  autotuneNext(benchmarkId: number | null): Promise<AutoTuneView>;
  autotuneCancel(): Promise<void>;
  autotuneState(): Promise<AutoTuneView | null>;
  onAutotune(cb: (v: AutoTuneView | null) => void): Promise<Unlisten>;
  overlayToggle(): Promise<boolean>;
  gpuInfo(): Promise<GpuInfo>;
  vramEstimate(): Promise<VramEstimate>;
  settings(): Promise<PerfSettings>;
  saveSettings(s: PerfSettings): Promise<PerfSettings>;
}

const on = <T>(name: string, cb: (p: T) => void): Promise<Unlisten> => listen<T>(name, (e) => cb(e.payload));

function createTauriPerf(): PerfApi {
  return {
    liveState: () => commands.liveState(),
    liveStart: () => commands.liveStart(),
    liveStop: () => commands.liveStop(),
    onSample: (cb) => on(EV.sample, cb),
    benchmarkStart: async (label) => {
      await commands.benchmarkStart(label);
    },
    benchmarkResult: (id) => commands.benchmarkResult(id),
    benchmarks: (limit) => commands.benchmarks(limit),
    onBenchmark: (cb) => on(EV.benchmark, cb),
    tweaks: () => commands.tweaks(),
    tweakApply: (id) => commands.tweakApply(id),
    tweakRevert: (id) => commands.tweakRevert(id),
    revertAll: () => commands.revertAll(),
    onTweaks: (cb) => on(EV.tweaks, () => cb()),
    autotuneStart: () => commands.autotuneStart(),
    autotuneNext: (id) => commands.autotuneNext(id),
    autotuneCancel: async () => {
      await commands.autotuneCancel();
    },
    autotuneState: () => commands.autotuneState(),
    onAutotune: (cb) => on(EV.autotune, cb),
    overlayToggle: () => commands.overlayToggle(),
    gpuInfo: () => commands.gpuInfo(),
    vramEstimate: () => commands.vramEstimate(),
    settings: async () => (await core.coreSettingsGet("perf")) as unknown as PerfSettings,
    saveSettings: async (s) => (await core.coreSettingsSet("perf", s as never)) as unknown as PerfSettings,
  };
}

let api: PerfApi | null = null;
export function perfApi(): PerfApi {
  api ??= isTauri() ? createTauriPerf() : createMockPerf();
  return api;
}

/** The error shape commands reject with (`ErrorPayload`), or anything else. */
export function errorCode(e: unknown): { code: string; detail: string | null } {
  if (e && typeof e === "object" && "code" in e) {
    const o = e as { code: string; detail?: string | null };
    return { code: o.code, detail: o.detail ?? null };
  }
  return { code: "unknown", detail: e instanceof Error ? e.message : typeof e === "string" ? e : null };
}
