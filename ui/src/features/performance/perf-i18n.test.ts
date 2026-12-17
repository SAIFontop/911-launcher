import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import ar from "./i18n/ar.json";
import en from "./i18n/en.json";
import { tweakKey } from "./i18n";

/** Same rules as src/i18n/i18n.test.ts, for the section's own "perf" namespace. */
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

const TWEAKS = [
  "game.preset_low", "game.preset_medium", "game.preset_high", "game.preset_ultra", "game.vram_guard",
  "data.light_effects", "win.power_plan", "win.game_mode", "win.hags", "win.standby_purge",
  "proc.priority", "proc.close_apps", "nv.profile",
];

describe("perf i18n", () => {
  it("en and ar have the same keys, none empty, same variables", () => {
    expect([...enFlat.keys()].filter((k) => !arFlat.has(k))).toEqual([]);
    expect([...arFlat.keys()].filter((k) => !enFlat.has(k))).toEqual([]);
    const vars = (s: string) => [...s.matchAll(/{{(\w+)}}/g)].map((m) => m[1]).sort().join(",");
    for (const [k, v] of enFlat) {
      expect(v.trim(), k).not.toBe("");
      expect(vars(arFlat.get(k) ?? ""), k).toBe(vars(v));
    }
  });

  it("every static tp()/tpx() key exists", () => {
    const missing: string[] = [];
    for (const f of readdirSync(__dirname).filter((f) => /\.tsx?$/.test(f) && !f.endsWith(".test.ts"))) {
      const text = readFileSync(join(__dirname, f), "utf8");
      for (const m of text.matchAll(/\btpx?\(\s*"([a-zA-Z0-9_.]+)"/g)) if (!enFlat.has(m[1])) missing.push(`${f}: ${m[1]}`);
    }
    expect(missing).toEqual([]);
  });

  it("dynamic key families resolve", () => {
    const keys = [
      ...TWEAKS.flatMap((id) => [`tweaks.item.${tweakKey(id)}.name`, `tweaks.item.${tweakKey(id)}.line`]),
      ...["persistent", "session", "notice"].map((k) => `tweaks.kind.${k}`),
      ...["game_settings", "game_data", "windows", "process", "driver"].map((k) => `tweaks.level.${k}`),
      ...["better", "worse", "no_difference"].map((k) => `bench.verdict.${k}`),
      ...["different_scene", "different_server", "too_far_apart", "too_few_frames"].map((k) => `bench.reason.${k}`),
      ...["close_game", "measure", "done", "cancelled"].map((k) => `autotune.instruction.${k}`),
    ];
    expect(keys.filter((k) => !enFlat.has(k))).toEqual([]);
  });

  it("covers every tweak the backend lists", () => {
    const rs = readFileSync(join(__dirname, "../../../../crates/l911-perf/src/tweaks.rs"), "utf8");
    const ids = [...rs.matchAll(/id: "([a-z]+\.[a-z0-9_]+)"/g)].map((m) => m[1]);
    expect(new Set(ids)).toEqual(new Set(TWEAKS));
  });
});
