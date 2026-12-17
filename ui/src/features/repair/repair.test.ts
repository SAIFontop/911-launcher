import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { createInstance } from "i18next";
import { describe, expect, it } from "vitest";
import kb from "../../../../rules/crash_kb.json";
import conflicts from "../../../../rules/conflicting_software.json";
import ar from "./i18n/ar.json";
import en from "./i18n/en.json";
import type { ScanReport } from "./ipc.gen";
import { createMockRepairSource } from "./mock";
import { CHECK_STATES, FIX_ALL, FIX_ROUTES, GENERIC_STATES, checkLine, fixAllCandidates, formatBytes, groupBySeverity, latestReport, mergeModsHealth } from "./model";

const RUST = join(__dirname, "../../../../crates/l911-repair/src");
const checksRs = readFileSync(join(RUST, "checks.rs"), "utf8");
const fixesRs = readFileSync(join(RUST, "fixes.rs"), "utf8");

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

async function translator(lng: "en" | "ar") {
  const i = createInstance();
  await i.init({ lng, resources: { en: { repair: en }, ar: { repair: ar } }, ns: ["repair"], defaultNS: "repair", interpolation: { escapeValue: false } });
  return (key: string, opts?: Record<string, unknown>) => String(i.t(key, opts as never));
}

/** check id → every state its Rust function can report. */
function rustStates(): Map<string, Set<string>> {
  const out = new Map<string, Set<string>>();
  const stateRe = /Severity::\w+,\s*(?:if [^{]*\{\s*"(\w+)"\s*\}\s*else\s*\{\s*"(\w+)"\s*\}|"(\w+)")/g;
  for (const m of checksRs.matchAll(/light\("([\w.]+)", \w+, (\w+)\)/g)) {
    const [, id, fn] = m;
    const start = checksRs.indexOf(`fn ${fn}(`);
    const rest = checksRs.slice(start + 3);
    const end = rest.search(/\n(?:async )?fn |\n\/\/ -{10}/);
    const body = rest.slice(0, end < 0 ? undefined : end);
    const set = new Set<string>();
    for (const s of body.matchAll(stateRe)) for (const g of s.slice(1)) if (g) set.add(g);
    out.set(id, set);
  }
  for (const m of checksRs.matchAll(/net_result\("([\w.]+)", Severity::\w+, "(\w+)"\)/g)) {
    if (!out.has(m[1])) out.set(m[1], new Set());
    out.get(m[1])!.add(m[2]);
  }
  return out;
}

/** The fix catalogue of fixes.rs: id → kind, route, steps. */
function catalogue() {
  const out: { id: string; kind: string; route?: string; steps: number }[] = [];
  const block = fixesRs.slice(fixesRs.indexOf("pub const CATALOGUE"), fixesRs.indexOf("];", fixesRs.indexOf("pub const CATALOGUE")));
  for (const m of block.matchAll(/(guide|route|run)\("([\w.]+)"(?:, ([^)]*\)?))?\)/g)) {
    const [, kind, id, rest = ""] = m;
    const route = kind === "route" ? /"([^"]+)"/.exec(rest)?.[1] : undefined;
    const steps = kind === "guide" ? Number(/(\d+)\s*$/.exec(rest)?.[1] ?? 0) : 0;
    out.push({ id, kind, route, steps });
  }
  return out;
}

describe("repair strings", () => {
  it("en and ar have the same keys, none empty, same variables", () => {
    expect([...enFlat.keys()].filter((k) => !arFlat.has(k))).toEqual([]);
    expect([...arFlat.keys()].filter((k) => !enFlat.has(k))).toEqual([]);
    const vars = (s: string) => [...s.matchAll(/{{(\w+)}}/g)].map((m) => m[1]).sort();
    for (const [k, v] of [...enFlat, ...arFlat]) expect(v.trim(), k).not.toBe("");
    for (const [k, v] of enFlat) expect(vars(arFlat.get(k) ?? ""), k).toEqual(vars(v));
  });

  it("every static rt(\"…\") key used in the section exists", () => {
    const missing: string[] = [];
    for (const f of readdirSync(__dirname).filter((f) => f.endsWith(".tsx"))) {
      const text = readFileSync(join(__dirname, f), "utf8");
      for (const m of text.matchAll(/\brt\(\s*"([a-zA-Z0-9_.]+)"/g)) if (!enFlat.has(m[1])) missing.push(`${f}: ${m[1]}`);
    }
    expect(missing).toEqual([]);
  });

  it("every check state the backend can send has a line in both languages", async () => {
    const rust = rustStates();
    expect([...rust.keys()].sort()).toEqual(Object.keys(CHECK_STATES).sort());
    for (const [id, states] of rust) {
      for (const s of states) expect(CHECK_STATES[id].includes(s) || GENERIC_STATES.includes(s), `${id}.${s}`).toBe(true);
    }
    for (const lng of ["en", "ar"] as const) {
      const t = await translator(lng);
      for (const [id, states] of Object.entries(CHECK_STATES)) {
        expect(t(`checks.${id}.name`), `${lng} ${id}.name`).not.toContain("checks.");
        for (const s of states) expect(t(`checks.${id}.${s}`, { count: 1 }), `${lng} ${id}.${s}`).not.toContain("checks.");
      }
      for (const s of GENERIC_STATES) expect(t(`state.${s}`, { seconds: 60 })).not.toContain("state.");
    }
  });

  it("every fix id has a label, routes match, guidance steps exist", async () => {
    const cat = catalogue();
    expect(cat.length).toBeGreaterThan(20);
    const ids = new Set(cat.map((c) => c.id));
    for (const f of (kb as unknown as { entries: { fix_ids?: string[] }[] }).entries.flatMap((r) => r.fix_ids ?? [])) expect(ids.has(f), `crash kb ${f}`).toBe(true);
    for (const e of (conflicts as { entries: { fix_id: string }[] }).entries) expect(ids.has(e.fix_id), `conflicts ${e.fix_id}`).toBe(true);
    const routes = Object.fromEntries(cat.filter((c) => c.kind === "route").map((c) => [c.id, c.route]));
    expect(routes).toEqual(FIX_ROUTES);
    expect(fixesRs).toContain(`pub const FIX_ALL: &[&str] = &[${FIX_ALL.map((f) => `"${f}"`).join(", ")}];`);
    for (const lng of ["en", "ar"] as const) {
      const t = await translator(lng);
      for (const c of cat) {
        expect(t(`fix.${c.id}`), `${lng} fix.${c.id}`).not.toContain("fix.");
        for (let i = 1; i <= c.steps; i++) expect(t(`guidance.${c.id}.${i}`), `${lng} guidance.${c.id}.${i}`).not.toContain("guidance.");
      }
    }
  });

  it("every plan note and blocked reason of fixes.rs has text", async () => {
    const t = await translator("ar");
    const notes = new Set([...fixesRs.matchAll(/\.note\("(\w+)"\)/g)].map((m) => `plan.note.${m[1]}`));
    for (const m of fixesRs.matchAll(/let note = if [^{]*\{ "(\w+)" \} else \{ "(\w+)" \}/g)) notes.add(`plan.note.${m[1]}`).add(`plan.note.${m[2]}`);
    for (const m of fixesRs.matchAll(/"(plan\.note\.\w+)"/g)) notes.add(m[1]);
    const blocked = new Set([...fixesRs.matchAll(/blocked = Some\((?:if [^{]*\{ "(\w+)" \} else \{ "(\w+)" \}|"(\w+)")/g)].flatMap((m) => m.slice(1).filter(Boolean).map((b) => `plan.blocked.${b}`)));
    expect(notes.size).toBeGreaterThan(10);
    expect(blocked.size).toBeGreaterThanOrEqual(5);
    for (const k of [...notes, ...blocked]) expect(t(k), k).not.toBe(k);
  });
});

describe("repair model", () => {
  it("formats lines with params", async () => {
    const t = await translator("en");
    expect(checkLine({ id: "cache.size", state: "over_limit", params: { light_mb: "2310", limit_mb: "2048" } }, t)).toBe("2310 MB, over the 2048 MB limit");
    expect(checkLine({ id: "cache.size", state: "timeout", params: { seconds: "300" } }, t)).toBe("Took longer than 300 s");
    expect(checkLine({ id: "x.y", state: "weird", params: {} }, t)).toBe("weird");
  });

  it("formats sizes", () => {
    expect(formatBytes(165 * 1024 ** 2)).toBe("165 MB");
    expect(formatBytes(21.5 * 1024 ** 3)).toBe("21.5 GB");
    expect(formatBytes(512)).toBe("512 B");
  });

  it("mock source: scan → plan → confirm with the token → fixed on rescan; no token changes nothing", async () => {
    const src = createMockRepairSource();
    const seen: number[] = [];
    const off = src.onProgress((p) => p.op === "scan" && seen.push(p.done));
    const r1 = await src.scan("quick");
    off();
    expect(seen.at(-1)).toBe(r1.results.length);
    expect(groupBySeverity(r1.results).map((g) => g.severity)).toEqual(["error", "warning", "info", "ok"]);
    expect(fixAllCandidates(r1).sort()).toEqual(["repair.gta5_settings", "repair.restore_fivem_files"]);

    const noToken = await src.apply("repair.cache_clean_light", null);
    expect(noToken[0].status).toBe("needs_confirm");
    expect((await src.scan("quick")).results.find((r) => r.id === "cache.size")?.state).toBe("over_limit");

    const plan = await src.plan("repair.cache_clean_light");
    expect(plan.changes.some((c) => c.target.endsWith("game-storage") && c.action === "keep")).toBe(true);
    const [out] = await src.apply("repair.cache_clean_light", plan.token ?? null);
    expect(out.status).toBe("done");
    expect(await src.apply("repair.cache_clean_light", plan.token ?? null).then((o) => o[0].status)).toBe("needs_confirm");
    const r2 = await src.scan("quick");
    expect(r2.results.find((r) => r.id === "cache.size")?.severity).toBe("ok");

    const all = await src.plan("all");
    const outs = await src.apply("all", all.token ?? null);
    expect(outs.map((o) => o.fix_id).sort()).toEqual(["repair.gta5_settings", "repair.restore_fivem_files"]);
    expect(fixAllCandidates(await src.scan("quick"))).toEqual([]);
  }, 20_000);

  it("guidance and route plans never carry a token", async () => {
    const src = createMockRepairSource();
    const g = await src.plan("sys.update_gpu_driver");
    expect(g.kind).toBe("guidance");
    expect(g.token ?? null).toBeNull();
    expect(g.notes).toEqual(["guidance.sys.update_gpu_driver.1", "guidance.sys.update_gpu_driver.2", "guidance.sys.update_gpu_driver.3"]);
    const r = await src.plan("perf.lower_settings");
    expect(r.kind).toBe("route");
    expect(r.route).toBe("/performance");
  });

  it("merges mods health and picks the latest report", () => {
    const base: ScanReport = {
      kind: "quick",
      started_at: 1,
      finished_at: 2,
      game_running: false,
      counts: { ok: 1, info: 1, warning: 0, error: 0 },
      results: [
        { id: "mods.conflicts", category: "mods", cost: "light", severity: "info", state: "delegated", params: {}, evidence: [], fixes: ["mods.review"], duration_ms: 1 },
        { id: "mods.broken", category: "mods", cost: "light", severity: "ok", state: "ok", params: { count: "2" }, evidence: [], fixes: [], duration_ms: 1 },
      ],
    };
    const none = mergeModsHealth(base, null);
    expect(none.counts).toEqual({ ok: 2, info: 0, warning: 0, error: 0 });
    const some = mergeModsHealth(base, { broken: [{ mod_id: "a", name: "Car pack", reason: "changed", target: "mods\\cars.rpf" }], unresolved_conflicts: 3 });
    expect(some.counts.warning).toBe(2);
    expect(some.results[0].params.count).toBe("3");
    expect(some.results.find((r) => r.id === "mods.broken")?.evidence).toEqual(["Car pack: changed (mods\\cars.rpf)"]);
    expect(latestReport(base, { ...base, kind: "full", finished_at: 5 })?.kind).toBe("full");
    expect(latestReport(null, base)).toBe(base);
  });
});
