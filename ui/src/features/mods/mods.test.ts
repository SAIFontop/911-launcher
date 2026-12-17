import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import weaponsSchema from "../../../../schemas/weapons.json";
import { boxesGlb, bytesToBase64, base64ToBytes, parseGlb } from "./glb";
import { decimalsOf, nums, scaleValue } from "./hooks";
import ar from "./i18n/ar.json";
import en from "./i18n/en.json";
import { createMockMods } from "./mock";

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
const rs = (f: string) => readFileSync(join(__dirname, "../../../../crates/l911-mods/src", f), "utf8");

describe("mods i18n", () => {
  it("en and ar have the same keys, none empty, same variables", () => {
    expect([...enFlat.keys()].filter((k) => !arFlat.has(k))).toEqual([]);
    expect([...arFlat.keys()].filter((k) => !enFlat.has(k))).toEqual([]);
    const vars = (s: string) => [...s.matchAll(/{{(\w+)}}/g)].map((m) => m[1]).sort().join(",");
    for (const [k, v] of enFlat) {
      expect(v.trim(), k).not.toBe("");
      expect(vars(arFlat.get(k) ?? ""), k).toBe(vars(v));
    }
  });

  it("every static tm()/tmx() key exists", () => {
    const missing: string[] = [];
    for (const f of readdirSync(__dirname).filter((f) => /\.tsx?$/.test(f) && !f.endsWith(".test.ts"))) {
      const text = readFileSync(join(__dirname, f), "utf8");
      for (const m of text.matchAll(/\btmx?\(\s*"([a-zA-Z0-9_.]+)"/g)) if (!enFlat.has(m[1])) missing.push(`${f}: ${m[1]}`);
    }
    expect(missing).toEqual([]);
  });

  it("covers every warning, error, kind and category the backend emits", () => {
    const src = ["staging.rs", "detect.rs", "service.rs", "engine.rs"].map(rs).join("\n");
    const warns = new Set([...src.matchAll(/Warning::new\("([a-z_]+)"/g)].map((m) => m[1]));
    expect([...warns].filter((w) => !enFlat.has(`warn.${w}`))).toEqual([]);
    const errs = [...rs("error.rs").matchAll(/=> "mods\.([a-z_]+)"/g)].map((m) => `errors.mods_${m[1]}`);
    expect(errs.filter((k) => !enFlat.has(k))).toEqual([]);
    const model = rs("model.rs");
    const kinds = ["pkg911", "oiv", "rpf", "visual_data", "loose_asset", "settings", "plugin", "graphics_preset", "graphics_edit", "weapons_edit"];
    for (const k of kinds) expect(enFlat.has(`kind.${k}`), k).toBe(true);
    expect(model).toContain("WeaponsEdit");
    for (const c of ["audio", "graphics", "models", "gameplay_data", "scripts", "plugin"]) expect(enFlat.has(`category.${c}`), c).toBe(true);
    for (const s of weaponsSchema.stats) expect(enFlat.has(`weapons.stat.${s.key}`), s.key).toBe(true);
    for (const n of [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]) expect(enFlat.has(`install.steps.${n}`)).toBe(true);
  });
});

describe("glb", () => {
  it("round-trips a mesh through GLB + base64", () => {
    const glb = boxesGlb([{ c: [0, 0, 0], s: [2, 1, 1] }, { c: [3, 0, 0], s: [1, 1, 1] }]);
    const m = parseGlb(base64ToBytes(bytesToBase64(glb)));
    expect(m.triangles).toBe(24);
    expect(m.positions.length).toBe(24 * 9);
    const max = Math.max(...m.positions.map(Math.abs));
    expect(max).toBeLessThanOrEqual(1.0001);
    for (let i = 0; i < m.normals.length; i += 3) expect(Math.hypot(m.normals[i], m.normals[i + 1], m.normals[i + 2])).toBeCloseTo(1, 4);
  });
  it("rejects non-GLB bytes", () => {
    expect(() => parseGlb(new Uint8Array([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20]))).toThrow();
  });
});

describe("value helpers", () => {
  it("scales multi-column values keeping decimals", () => {
    expect(scaleValue(" 1.0000 0.5000 0.0000", 1.5)).toBe("1.5000 0.7500 0.0000");
    expect(nums(" 1 2  3")).toEqual([1, 2, 3]);
    expect(decimalsOf("0.800000")).toBe(6);
    expect(decimalsOf("12")).toBe(0);
  });
});

describe("mock flow", () => {
  it("imports, plans and installs through the 10 steps", async () => {
    const api = createMockMods();
    const seen: number[] = [];
    await api.onProgress((p) => seen.push(p.step));
    const before = (await api.list()).length;
    const s = await api.import("C:\\mods\\police.oiv");
    expect(s.kind).toBe("oiv");
    const plan = await api.plan(s.staging_id, {});
    expect(plan.ops.length).toBeGreaterThan(0);
    const m = await api.install(s.staging_id, {});
    expect((await api.list()).length).toBe(before + 1);
    expect(new Set(seen)).toEqual(new Set([1, 2, 3, 4, 7, 8, 9, 10]));
    await api.uninstall(m.id);
    expect((await api.list()).length).toBe(before);
  }, 10_000);
  it("refuses executables and locks weapons off private servers", async () => {
    const api = createMockMods();
    await expect(api.import("trainer.exe")).rejects.toMatchObject({ code: "mods.rejected" });
    await expect(api.weaponApply({ server_key: "public", local: false }, [])).rejects.toMatchObject({ code: "mods.locked" });
    await api.weaponApply({ server_key: null, local: true }, [{ weapon: "WEAPON_PISTOL", stat: "Damage", value: "33" }]);
    const p = (await api.weapons()).weapons.find((w) => w.name === "WEAPON_PISTOL")!;
    expect(p.stats.find((s) => s.key === "Damage")!.edited).toBe("33");
  });
});
