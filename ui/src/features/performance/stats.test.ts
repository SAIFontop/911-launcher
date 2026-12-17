import { describe, expect, it } from "vitest";
import { frameStats, frametimeSeries, percentileSorted, signedPct } from "./stats";

describe("frame stats (same rules as l911-perf)", () => {
  it("computes avg FPS from total time, lows from nearest-rank percentiles", () => {
    // 99 frames at 10 ms + 1 frame at 50 ms.
    const ft = [...Array(99).fill(10), 50];
    const s = frameStats(ft);
    expect(s.frames).toBe(100);
    expect(s.avgFps).toBeCloseTo((1000 * 100) / 1040, 6);
    expect(s.p99).toBe(10); // rank ceil(0.99·100) = 99 → 10 ms
    expect(s.low1).toBeCloseTo(100, 6);
    expect(s.low01).toBeCloseTo(20, 6); // rank 100 → 50 ms
    expect(s.stddev).toBeCloseTo(Math.sqrt((99 * 0.4 ** 2 + 39.6 ** 2) / 100), 6);
  });

  it("handles empty input and bad values", () => {
    expect(frameStats([]).avgFps).toBeNull();
    expect(frameStats([NaN, -1, 0]).frames).toBe(0);
    expect(percentileSorted([], 99)).toBeNull();
  });

  it("formats signed percentages", () => {
    expect(signedPct(12.46)).toBe("+12.5");
    expect(signedPct(-3)).toBe("−3.0");
    expect(signedPct(null)).toBeNull();
  });

  it("places frames of each second between 0 and n", () => {
    const [xs, ys] = frametimeSeries(
      [
        { at: 0, frametimes: [500, 500] },
        { at: 1, frametimes: [250, 250, 250, 250] },
      ],
      10,
    );
    expect(ys).toEqual([500, 500, 250, 250, 250, 250]);
    expect(xs[0]).toBeCloseTo(0.5);
    expect(xs[1]).toBeCloseTo(1);
    expect(xs.at(-1)).toBeCloseTo(2);
  });
});
