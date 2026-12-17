import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import ar from "./i18n/ar.json";
import en from "./i18n/en.json";
import type { CrashSummary } from "./ipc.gen";
import { createMockCrashSource } from "./mock";
import { EXCEPTION_KEYS, countByConfidence, crashTitle, dayKey, fixRoute, formatRate, groupByDay } from "./model";
import kb from "../../../../rules/crash_kb.json";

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

describe("crash strings", () => {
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

  it("every static ct(\"…\") key used in the section exists", () => {
    const missing: string[] = [];
    for (const f of readdirSync(__dirname).filter((f) => f.endsWith(".tsx"))) {
      const text = readFileSync(join(__dirname, f), "utf8");
      for (const m of text.matchAll(/\bct\(\s*"([a-zA-Z0-9_.]+)"/g)) if (!enKeys.has(m[1])) missing.push(`${f}: ${m[1]}`);
    }
    expect(missing).toEqual([]);
  });

  it("dynamic key families resolve", () => {
    const families: Record<string, string[]> = {
      "range.{}": ["day", "week", "month", "quarter", "all"],
      "confidence.{}": ["confirmed", "likely", "unknown"],
      "category.{}": ["game", "fivem", "system", "gpu_driver", "overlay", "injector", "third_party"],
      "pattern.factor.{}": ["mod", "server", "profile", "build"],
      "report.tabs.{}": ["cause", "details", "log"],
      "report.accessKind.{}": ["read", "write", "execute"],
      "timeline.{}": ["today", "yesterday"],
      "exception.{}": EXCEPTION_KEYS,
    };
    const missing = Object.entries(families).flatMap(([p, ids]) => ids.map((id) => p.replace("{}", id)).filter((k) => !enKeys.has(k)));
    expect(missing).toEqual([]);
  });

  it("every fix id and evidence kind in the bundled KB has a label", () => {
    const entries = (kb as { entries: { fix_ids: string[]; require: string[] }[] }).entries;
    const fixes = new Set(entries.flatMap((e) => e.fix_ids));
    expect([...fixes].filter((f) => !enKeys.has(`fix.${f}`))).toEqual([]);
    const kinds = new Set(entries.flatMap((e) => e.require));
    expect([...kinds].filter((k) => !enKeys.has(`evidence.${k}`))).toEqual([]);
  });
});

const row = (over: Partial<CrashSummary>): CrashSummary => ({
  id: "x",
  at: 0,
  signature: "s",
  short_signature: "s",
  exception_code: "0xC0000005",
  module: null,
  offset: null,
  build: null,
  fivem_name: null,
  server_key: null,
  server_name: null,
  kb_id: null,
  confidence: "unknown",
  summary: "raw summary",
  title_en: null,
  title_ar: null,
  same_signature: 0,
  ...over,
});

describe("crash model", () => {
  it("routes fixes to the section that owns them", () => {
    expect(fixRoute("perf.lower_textures")).toBe("/performance");
    expect(fixRoute("mods.review")).toBe("/mods");
    expect(fixRoute("repair.cache_clean_light")).toBe("/repair");
    expect(fixRoute("sys.update_gpu_driver")).toBe("/repair");
  });

  it("titles follow the UI language and fall back to the raw summary", () => {
    const c = row({ title_en: "GPU", title_ar: "كرت" });
    expect(crashTitle(c, "ar")).toBe("كرت");
    expect(crashTitle(c, "en")).toBe("GPU");
    expect(crashTitle(row({}), "ar")).toBe("raw summary");
    const fake = (k: string, o?: Record<string, unknown>) => (o ? `${k}:${String(o.exception)}:${String(o.module)}` : k);
    expect(crashTitle(row({ module: "x.dll" }), "en", fake)).toBe("timeline.rawTitle:exception.access_violation:x.dll");
    expect(crashTitle(row({ exception_code: "0xdeadbeef" }), "en", fake)).toBe("raw summary");
  });

  it("groups by local day, newest first", () => {
    const d1 = new Date(2026, 11, 15, 22, 0).getTime();
    const d1b = new Date(2026, 11, 15, 9, 0).getTime();
    const d2 = new Date(2026, 11, 16, 1, 0).getTime();
    const g = groupByDay([row({ id: "a", at: d1b }), row({ id: "b", at: d2 }), row({ id: "c", at: d1 }), row({ id: "n", at: null })]);
    expect(g.map((x) => x.key)).toEqual([dayKey(d2), dayKey(d1), "unknown"]);
    expect(g[1].items.map((x) => x.id)).toEqual(["c", "a"]);
  });

  it("counts by confidence and formats rates", () => {
    expect(countByConfidence([row({ confidence: "likely" }), row({ confidence: "likely" }), row({})])).toEqual({ confirmed: 0, likely: 2, unknown: 1 });
    expect(formatRate(0.6)).toBe("0.6");
    expect(formatRate(1 / 7)).toBe("0.14");
    expect(formatRate(null)).toBe("—");
  });
});

describe("mock source", () => {
  it("has every confidence level and filters by range", async () => {
    const src = createMockCrashSource(() => new Date(2026, 11, 17, 12).getTime());
    const all = await src.list("all");
    expect(new Set(all.map((c) => c.confidence))).toEqual(new Set(["confirmed", "likely", "unknown"]));
    expect((await src.list("day")).length).toBeLessThan(all.length);
    const r = await src.get(all[0].id);
    expect(r.id).toBe(all[0].id);
    expect(JSON.stringify(all)).not.toMatch(/\\Users\\/);
  });
});
