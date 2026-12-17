import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import vs from "../../../../schemas/visualsettings.json";
import ar from "./i18n/ar.json";
import en from "./i18n/en.json";
import type { VsSchema } from "./ipc.gen";
import { formatNumber, kindOf, languageOf, visualKindOf, vsRange, vsSafe } from "./model";

/* ---------------- the `files:` namespace (same rules as src/i18n/i18n.test.ts) ---------------- */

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
const base = (keys: Iterable<string>) => new Set([...keys].map((k) => k.replace(PLURAL, "")));
const enKeys = base(enFlat.keys());
const arKeys = base(arFlat.keys());
const sources = readdirSync(__dirname)
  .filter((f) => /\.tsx?$/.test(f) && !f.endsWith(".test.ts") && f !== "ipc.gen.ts")
  .map((f) => readFileSync(join(__dirname, f), "utf8"));

describe("files: strings", () => {
  it("en and ar have the same keys", () => {
    expect([...enKeys].filter((k) => !arKeys.has(k))).toEqual([]);
    expect([...arKeys].filter((k) => !enKeys.has(k))).toEqual([]);
  });

  it("has no empty strings and the same variables", () => {
    for (const [k, v] of [...enFlat, ...arFlat]) expect(v.trim(), k).not.toBe("");
    const vars = (s: string) => [...s.matchAll(/{{(\w+)}}/g)].map((m) => m[1]);
    for (const [k, v] of arFlat) {
      const enV = enFlat.get(k) ?? enFlat.get(k.replace(PLURAL, "_other"));
      for (const x of vars(v)) expect(enV && vars(enV).includes(x), `${k}: {{${x}}}`).toBe(true);
    }
  });

  it("has every Arabic plural form where English pluralises", () => {
    const enPlural = new Set([...enFlat.keys()].filter((k) => PLURAL.test(k)).map((k) => k.replace(PLURAL, "")));
    for (const k of enPlural) for (const f of ["zero", "one", "two", "few", "many", "other"]) expect(arFlat.has(`${k}_${f}`), `${k}_${f}`).toBe(true);
  });

  it("every static files: key used in the code exists", () => {
    const missing: string[] = [];
    for (const src of sources) for (const m of src.matchAll(/\bt\(\s*"files:([a-zA-Z0-9_.]+)"/g)) if (!enKeys.has(m[1])) missing.push(m[1]);
    expect(missing).toEqual([]);
  });

  it("every dynamic key family resolves", () => {
    const families: Record<string, string[]> = {
      "state.{}": ["original", "modified", "missing", "foreign", "corrupt", "managed"],
      "stateShort.{}": ["original", "modified", "missing", "foreign", "corrupt", "managed"],
      "stateCount.{}": ["modified", "missing", "foreign", "corrupt", "managed"],
      "encoding.{}": ["utf8", "utf8_bom", "utf16_le", "utf16_be", "latin1"],
      "impact.{}": ["none", "low", "medium", "high", "very_high"],
      "visual.kind.{}": ["gta5_settings", "visualsettings", "fivem_cfg", "citizenfx_ini"],
      "source.{}": ["files", "mods", "repair"],
    };
    const missing = Object.entries(families).flatMap(([p, ids]) => ids.map((id) => p.replace("{}", id)).filter((k) => !enKeys.has(k)));
    expect(missing).toEqual([]);
  });
});

/* ---------------- model helpers ---------------- */

describe("model", () => {
  it("classifies files like the backend", () => {
    expect(kindOf("C:\\x\\citizen\\common\\data\\visualsettings.dat")).toBe("visual_settings");
    expect(kindOf("a/b/gameconfig.XML")).toBe("xml");
    expect(kindOf("update.rpf")).toBe("rpf");
    expect(kindOf("prop.ydr")).toBe("gta_resource");
    expect(languageOf("fivem.cfg")).toBe("cfg");
    expect(visualKindOf("C:\\Users\\x\\AppData\\Roaming\\CitizenFX\\GTA5_Settings.xml")).toBe("gta5_settings");
    expect(visualKindOf("C:\\a\\other.xml")).toBeNull();
  });

  it("slider ranges always contain the value, the game's value and the safe band", () => {
    const schema = vs as unknown as VsSchema;
    for (const def of schema.keys) {
      for (const value of [def.default ?? 0, (def.default ?? 0) * 10 + 1, -5]) {
        const r = vsRange(value, def, schema);
        expect(r.min <= value && value <= r.max, `${def.key} ${value} in ${r.min}..${r.max}`).toBe(true);
        if (def.default != null) expect(r.min <= def.default && def.default <= r.max, def.key).toBe(true);
        if (r.safe) expect(r.min <= r.safe[0] && r.safe[1] <= r.max, def.key).toBe(true);
        expect(r.step).toBeGreaterThan(0);
      }
    }
    const hour = schema.keys.find((k) => k.key === "emissive.night.start.time")!;
    expect(vsSafe(hour, schema)).toEqual([0, 24]);
  });

  it("formats numbers the short way the game writes them", () => {
    expect(formatNumber(1)).toBe("1");
    expect(formatNumber(0.30000000000000004)).toBe("0.3");
    expect(formatNumber(-2.5)).toBe("-2.5");
  });
});

/* ---------------- the browser mock keeps the backend's contract ---------------- */

describe("mock api", () => {
  it("visual edit changes only the value", async () => {
    const { createMockApi } = await import("./mock");
    const api = createMockApi();
    const doc = await api.visualGet("fivem_cfg");
    const before = (await api.read(doc.path)).text;
    const next = await api.visualSet("fivem_cfg", [{ key: "convar:cl_drawFPS", value: "false" }], doc.hash ?? null);
    expect(next.entries.find((e) => e.key === "convar:cl_drawFPS")?.value).toBe("false");
    const after = (await api.read(doc.path)).text;
    expect(after.split("\r\n").filter((l, i) => l !== before.split("\r\n")[i])).toEqual(['seta "cl_drawFPS" "false"']);
    expect(next.backup_id).toBeTruthy();
  });
});
