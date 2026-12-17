import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import ar from "./i18n/ar.json";
import en from "./i18n/en.json";
import demo from "./demo.gen.json";
import { END_REASONS, RANGES, baselineRate, bucketFor, deltaPct, durationParts, eventDetail, formatDuration, isAbove, relativeDay } from "./format";
import { FACTORS } from "./CrashesPanel";
import { toConnectionImports, toImports } from "./source";
import { createMockStatsSource } from "./mock";
import type { Tr } from "./strings";

const PLURAL = /_(zero|one|two|few|many|other)$/;

function flatten(obj: unknown, prefix = ""): Map<string, string> {
  const out = new Map<string, string>();
  for (const [k, v] of Object.entries(obj as Record<string, unknown>)) {
    const key = prefix ? `${prefix}.${k}` : k;
    if (v && typeof v === "object") for (const [kk, vv] of flatten(v, key)) out.set(kk, vv);
    else out.set(key, String(v));
  }
  return out;
}
const enFlat = flatten(en);
const arFlat = flatten(ar);
const base = (m: Map<string, string>) => new Set([...m.keys()].map((k) => k.replace(PLURAL, "")));
const enKeys = base(enFlat);
const arKeys = base(arFlat);

/** Minimal translator over the English bundle for the pure helpers. */
const tr: Tr = (key, opts) => {
  const raw = enFlat.get(key) ?? key;
  return raw.replace(/{{(\w+)}}/g, (_, v: string) => String(opts?.[v] ?? ""));
};

describe("stats strings", () => {
  it("en and ar have the same keys", () => {
    expect([...enKeys].filter((k) => !arKeys.has(k))).toEqual([]);
    expect([...arKeys].filter((k) => !enKeys.has(k))).toEqual([]);
  });

  it("has no empty strings and keeps interpolation variables", () => {
    const vars = (s: string) => new Set([...s.matchAll(/{{(\w+)}}/g)].map((m) => m[1]));
    for (const [k, v] of [...enFlat, ...arFlat]) expect(v.trim(), k).not.toBe("");
    for (const [k, v] of enFlat) {
      if (PLURAL.test(k)) continue;
      expect([...vars(arFlat.get(k) ?? "")].sort(), k).toEqual([...vars(v)].sort());
    }
  });

  it("Arabic has every plural form where English pluralises", () => {
    const plural = new Set([...enFlat.keys()].filter((k) => PLURAL.test(k)).map((k) => k.replace(PLURAL, "")));
    for (const k of plural) for (const f of ["zero", "one", "two", "few", "many", "other"]) expect(arFlat.has(`${k}_${f}`), `${k}_${f}`).toBe(true);
  });

  it('every static st("…") / tr("…") key used in the section exists', () => {
    const missing: string[] = [];
    for (const f of readdirSync(__dirname).filter((f) => /\.tsx?$/.test(f) && !f.endsWith(".test.ts"))) {
      const text = readFileSync(join(__dirname, f), "utf8");
      for (const m of text.matchAll(/\b(?:st|tr)\(\s*"([a-zA-Z0-9_.]+)"/g)) if (!enKeys.has(m[1])) missing.push(`${f}: ${m[1]}`);
    }
    expect(missing).toEqual([]);
  });

  it("dynamic key families resolve", () => {
    const coreGen = readFileSync(join(__dirname, "../../lib/ipc/core.gen.ts"), "utf8");
    const eventKinds = [...coreGen.matchAll(/\{ type: "(\w+)"; data/g)].map((m) => m[1]).filter((k) => k !== "PerfSample");
    expect(eventKinds.length).toBeGreaterThanOrEqual(15);
    const families: Record<string, string[]> = {
      "range.{}": RANGES,
      "sessions.end.{}": END_REASONS,
      "sessions.{}": ["today", "yesterday"],
      "crashes.by.{}": FACTORS,
      "events.kind.{}": eventKinds,
    };
    const missing = Object.entries(families).flatMap(([p, ids]) => ids.map((id) => p.replace("{}", id)).filter((k) => !enKeys.has(k)));
    expect(missing).toEqual([]);
  });
});

describe("stats formatting", () => {
  it("durations", () => {
    expect(formatDuration(0, tr)).toBe("<1m");
    expect(formatDuration(59, tr)).toBe("<1m");
    expect(formatDuration(45 * 60, tr)).toBe("45m");
    expect(formatDuration(3600, tr)).toBe("1h");
    expect(formatDuration(38 * 3600 + 12 * 60 + 40, tr)).toBe("38h 12m");
    expect(formatDuration(118 * 3600 + 5 * 60, tr)).toBe("118h");
    expect(durationParts(38 * 3600 + 12 * 60 + 59)).toEqual({ h: 38, m: 12 });
  });

  it("deltas, buckets and days", () => {
    expect(deltaPct(150, 100)).toBe(50);
    expect(deltaPct(50, 100)).toBe(-50);
    expect(deltaPct(10, 0)).toBeNull();
    expect(deltaPct(10, null)).toBeNull();
    expect(bucketFor("month")).toBe("day");
    expect(bucketFor("all")).toBe("week");
    const now = new Date(2026, 11, 17, 21, 30).getTime();
    expect(relativeDay(new Date(2026, 11, 17, 0, 5).getTime(), now)).toBe("today");
    expect(relativeDay(new Date(2026, 11, 16, 23, 0).getTime(), now)).toBe("yesterday");
    expect(relativeDay(new Date(2026, 11, 10).getTime(), now)).toBeNull();
  });

  it("calls out factors clearly above the usual crash rate", () => {
    const b = baselineRate(3, 30);
    expect(b).toBeCloseTo(0.1);
    const row = (crashes: number, sessions: number) => ({ factor: "mod" as const, value: "x", label: null, crashes, sessions, rate: crashes / sessions });
    expect(isAbove(row(3, 14), b)).toBe(true);
    expect(isAbove(row(3, 30), b)).toBe(false);
    expect(isAbove(row(1, 2), b)).toBe(false); // one crash is not a pattern
  });

  it("summarises logged events", () => {
    expect(eventDetail("ServerConnected", JSON.stringify({ endpoint: "1.2.3.4:30120", server_name: "Nightfall" }))).toBe("Nightfall");
    expect(eventDetail("GameStarted", JSON.stringify({ pid: 1, build: 3258, at: 0 }))).toBe("b3258");
    expect(eventDetail("GameFileChanged", JSON.stringify({ path: "C:\\x\\citizen\\common\\data\\visualsettings.dat" }))).toBe("data/visualsettings.dat");
    expect(eventDetail("Notify", "not json")).toBe("");
    expect(eventDetail("GameExited", JSON.stringify({ pid: 1, exit_code: 0 }))).toBe("");
    expect(eventDetail("GameExited", JSON.stringify({ pid: 1, exit_code: -1073741819 }))).toBe("0xC0000005");
  });
});

describe("crash history import", () => {
  it("maps the crash section's rows and skips rows without a time", () => {
    const rows = [
      { id: "a", at: 1_700_000_000_000.4, signature: "sig", server_key: "k", server_name: "N", build: 3258 },
      { id: "b", at: null, signature: "", server_key: null, server_name: null, build: null },
    ];
    expect(toImports(rows)).toEqual([
      { crash_id: "a", at: 1_700_000_000_000, signature: "sig", server_key: "k", server_name: "N", build: 3258, profile_id: null, mods: [] },
    ]);
  });
});

describe("demo data (real recorder output)", () => {
  it("is consistent across commands", async () => {
    const src = createMockStatsSource();
    for (const r of RANGES) {
      const s = await src.summary(r);
      const p = await src.byPeriod(r, bucketFor(r));
      const servers = await src.byServer(r);
      expect(p.points.reduce((n, x) => n + x.play_s, 0), r).toBeGreaterThanOrEqual(s.play_s - p.points.length);
      expect(p.points.reduce((n, x) => n + x.play_s, 0), r).toBeLessThanOrEqual(s.play_s + p.points.length);
      expect(servers.reduce((n, x) => n + x.play_s, 0), r).toBeGreaterThanOrEqual(s.play_s - servers.length);
      expect(s.top_server?.server_key, r).toBe(servers.find((x) => x.server_key)?.server_key);
    }
    const week = await src.summary("week");
    const all = await src.summary("all");
    expect(week.play_s).toBeLessThan(all.play_s);
    expect(all.streak.recent.length).toBeGreaterThan(0);
    expect((await src.status()).live?.ended_at ?? null).toBeNull();
    expect(demo.import.added).toBe(3);
  });
});

describe("connection history backfill", () => {
  it("maps servers' finished stays and leaves the live one to the recorder", () => {
    const base = { endpoint_kind: "direct" as const, server_key: "abc", server_name: "ABC RP", build: 3258, source: "log" as const };
    const rows = [
      { ...base, id: 1, connected_at: 1000, disconnected_at: 5000, reason: "log_end", endpoint: "203.0.113.10:30120" },
      { ...base, id: 2, connected_at: 9000, disconnected_at: null, reason: null, endpoint: "cfx.re/join/abc", source: "live" as const },
    ];
    expect(toConnectionImports(rows)).toEqual([
      { connected_at: 1000, disconnected_at: 5000, reason: "log_end", endpoint: "203.0.113.10:30120", server_key: "abc", server_name: "ABC RP", build: 3258 },
    ]);
  });
});
