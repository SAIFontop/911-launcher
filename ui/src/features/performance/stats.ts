/**
 * Same definitions as `crates/l911-perf/src/stats.rs` (SYSTEM.md 2.6):
 * avg FPS = 1000·n / Σ frame time; 1 % low = 1000 / P99(frame time); 0.1 % low = 1000 / P99.9;
 * percentiles nearest-rank; deviation = population standard deviation.
 */
export interface FrameStatsTs {
  frames: number;
  avgFps: number | null;
  low1: number | null;
  low01: number | null;
  frametimeAvg: number | null;
  p99: number | null;
  stddev: number | null;
}

export function percentileSorted(sorted: number[], p: number): number | null {
  if (sorted.length === 0) return null;
  const rank = Math.max(1, Math.ceil((p / 100) * sorted.length));
  return sorted[Math.min(rank, sorted.length) - 1];
}

export function frameStats(frametimes: number[]): FrameStatsTs {
  const ft = frametimes.filter((x) => Number.isFinite(x) && x > 0);
  const n = ft.length;
  if (n === 0) return { frames: 0, avgFps: null, low1: null, low01: null, frametimeAvg: null, p99: null, stddev: null };
  const sum = ft.reduce((a, b) => a + b, 0);
  const mean = sum / n;
  const sorted = [...ft].sort((a, b) => a - b);
  const p99 = percentileSorted(sorted, 99)!;
  const p999 = percentileSorted(sorted, 99.9)!;
  const variance = ft.reduce((a, b) => a + (b - mean) ** 2, 0) / n;
  return {
    frames: n,
    avgFps: (1000 * n) / sum,
    low1: 1000 / p99,
    low01: 1000 / p999,
    frametimeAvg: mean,
    p99,
    stddev: Math.sqrt(variance),
  };
}

/** `+12.5 %` style; null → null. */
export const signedPct = (v: number | null | undefined, digits = 1) =>
  v == null || !Number.isFinite(v) ? null : `${v > 0 ? "+" : v < 0 ? "−" : "±"}${Math.abs(v).toFixed(digits)}`;

export const fmt = (v: number | null | undefined, digits = 0) => (v == null || !Number.isFinite(v) ? "—" : v.toFixed(digits));

/** Flattens the last `seconds` of live samples into frame-time chart data: x = seconds into the window (0…n). */
export function frametimeSeries(history: { at: number; frametimes: (number | null)[] }[], seconds: number): [number[], number[]] {
  const xs: number[] = [];
  const ys: number[] = [];
  const recent = history.slice(-seconds);
  recent.forEach((s, i) => {
    const fts = s.frametimes.filter((x): x is number => x != null);
    const sum = fts.reduce((a, b) => a + b, 0) || 1000;
    let t = 0;
    for (const ft of fts) {
      t += ft;
      xs.push(Math.round((i + Math.min(t / sum, 1)) * 1000) / 1000);
      ys.push(ft);
    }
  });
  return [xs, ys];
}
