import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";
import { describe, expect, it } from "vitest";
import ar from "./ar.json";
import en from "./en.json";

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

const base = (keys: Iterable<string>) => new Set([...keys].map((k) => k.replace(PLURAL, "")));
const enFlat = flatten(en);
const arFlat = flatten(ar);
const enKeys = base(enFlat.keys());
const arKeys = base(arFlat.keys());

const SRC = join(__dirname, "..");

/**
 * Section namespaces (`ui/src/features/<section>/i18n/{en,ar}.json`, registered with
 * `addResourceBundle`). Strings stay in the sections; this test checks them like the global files.
 * `fns` = the section's own translate helpers that resolve inside its namespace.
 */
const NS_ALIASES: Record<string, { ns: string; fns: string[] }> = {
  crashes: { ns: "crashes", fns: ["ct", "tr"] },
  performance: { ns: "perf", fns: ["tp", "tpx"] },
};
interface Namespace {
  ns: string;
  folder: string;
  fns: string[];
  en: Map<string, string>;
  ar: Map<string, string>;
}
const FEATURES = join(SRC, "features");
const namespaces: Namespace[] = readdirSync(FEATURES)
  .filter((f) => existsSync(join(FEATURES, f, "i18n", "en.json")))
  .map((folder) => {
    const read = (lng: string) => flatten(JSON.parse(readFileSync(join(FEATURES, folder, "i18n", `${lng}.json`), "utf8")));
    const alias = NS_ALIASES[folder] ?? { ns: folder, fns: [] };
    return { folder, ...alias, en: read("en"), ar: existsSync(join(FEATURES, folder, "i18n", "ar.json")) ? read("ar") : new Map() };
  });
const nsKeys = new Map(namespaces.map((n) => [n.ns, base(n.en.keys())]));
function sources(dir = SRC): string[] {
  return readdirSync(dir).flatMap((f) => {
    const p = join(dir, f);
    if (statSync(p).isDirectory()) return sources(p);
    return /\.(tsx?|mts)$/.test(f) && !/\.test\.tsx?$/.test(f) ? [p] : [];
  });
}

describe("i18n en/ar parity", () => {
  it("has the same keys in both languages (plural forms aside)", () => {
    expect([...enKeys].filter((k) => !arKeys.has(k))).toEqual([]);
    expect([...arKeys].filter((k) => !enKeys.has(k))).toEqual([]);
  });

  it("has no empty strings", () => {
    for (const [k, v] of [...enFlat, ...arFlat]) expect(v.trim(), k).not.toBe("");
  });

  it("keeps the same interpolation variables", () => {
    const vars = (s: string) => [...s.matchAll(/{{(\w+)}}/g)].map((m) => m[1]).sort();
    for (const k of enKeys) {
      const enV = new Set([...enFlat].filter(([kk]) => kk.replace(PLURAL, "") === k).flatMap(([, v]) => vars(v)));
      const arV = new Set([...arFlat].filter(([kk]) => kk.replace(PLURAL, "") === k).flatMap(([, v]) => vars(v)));
      // Arabic may drop {{count}} in dual/singular forms (e.g. "مودين"), never add unknown ones.
      for (const v of arV) expect(enV.has(v), `${k}: {{${v}}}`).toBe(true);
      for (const v of enV) if (v !== "count") expect(arV.has(v), `${k}: {{${v}}}`).toBe(true);
    }
  });

  it("covers every Arabic plural category where English pluralises", () => {
    const enPlural = new Set([...enFlat.keys()].filter((k) => PLURAL.test(k)).map((k) => k.replace(PLURAL, "")));
    for (const k of enPlural) {
      for (const form of ["zero", "one", "two", "few", "many", "other"]) {
        expect(arFlat.has(`${k}_${form}`), `${k}_${form}`).toBe(true);
      }
    }
  });
});

describe("i18n section namespaces", () => {
  it("finds the section namespaces", () => {
    expect(namespaces.map((n) => n.ns)).toEqual(expect.arrayContaining(["crashes", "files", "perf"]));
  });

  it.each(namespaces.map((n) => [n.ns, n] as const))("%s: en/ar parity, no empty strings, same variables", (_ns, n) => {
    const enK = base(n.en.keys());
    const arK = base(n.ar.keys());
    expect([...enK].filter((k) => !arK.has(k))).toEqual([]);
    expect([...arK].filter((k) => !enK.has(k))).toEqual([]);
    for (const [k, v] of [...n.en, ...n.ar]) expect(v.trim(), `${n.ns}:${k}`).not.toBe("");
    const vars = (m: Map<string, string>, k: string) =>
      new Set([...m].filter(([kk]) => kk.replace(PLURAL, "") === k).flatMap(([, v]) => [...v.matchAll(/{{(\w+)}}/g)].map((x) => x[1])));
    for (const k of enK) {
      const enV = vars(n.en, k);
      const arV = vars(n.ar, k);
      for (const v of arV) expect(enV.has(v), `${n.ns}:${k}: {{${v}}}`).toBe(true);
      for (const v of enV) if (v !== "count") expect(arV.has(v), `${n.ns}:${k}: {{${v}}}`).toBe(true);
    }
  });

  it("does not shadow a global top-level key", () => {
    // `t("files:x")` and `t("files.x")` must not be confused: a namespace is never also a global block.
    for (const n of namespaces) expect(Object.keys(en), n.ns).not.toContain(n.ns);
  });
});

describe("i18n key usage", () => {
  it("every static t(\"…\") / t(\"ns:…\") key used in the source exists", () => {
    const missing: string[] = [];
    for (const file of sources()) {
      const text = readFileSync(file, "utf8");
      for (const m of text.matchAll(/\bt\(\s*"(?:([a-zA-Z]+):)?([a-zA-Z0-9_.]+)"/g)) {
        const [, ns, key] = m;
        const known = ns ? nsKeys.get(ns) : enKeys;
        if (!known?.has(key)) missing.push(`${relative(SRC, file)}: ${ns ? `${ns}:` : ""}${key}`);
      }
    }
    expect(missing).toEqual([]);
  });

  it("every section helper key (ct/tp/…) exists in its namespace", () => {
    const missing: string[] = [];
    for (const n of namespaces.filter((x) => x.fns.length > 0)) {
      const keys = nsKeys.get(n.ns)!;
      const re = new RegExp(`\\b(?:${n.fns.join("|")})\\(\\s*"([a-zA-Z0-9_.]+)"`, "g");
      for (const file of sources(join(FEATURES, n.folder))) {
        for (const m of readFileSync(file, "utf8").matchAll(re)) {
          if (!keys.has(m[1])) missing.push(`${relative(SRC, file)}: ${n.ns}:${m[1]}`);
        }
      }
    }
    expect(missing).toEqual([]);
  });

  it("every dynamic key family resolves for all its members", () => {
    const families: Record<string, string[]> = {
      "nav.{}": ["play", "servers", "mods", "files", "repair", "crashes", "performance", "stats", "settings"],
      "preflight.step.{}": ["game", "server", "build", "mods", "profile", "cache", "performance", "launch", "monitor"],
      "preflight.status.{}": ["pending", "running", "ok", "warn", "skipped", "failed"],
      "ready.{}.label": ["build", "mods", "cache", "vram", "crashes"],
      "ready.{}.why": ["build", "mods", "cache", "vram", "crashes"],
      "ready.{}.ok": ["build", "mods", "cache", "vram", "crashes"],
      "ready.{}.warn": ["build", "mods", "cache", "vram", "crashes"],
      "ready.{}.danger": ["build", "mods", "cache", "vram", "crashes"],
      "play.button.{}": ["play", "checking", "applying", "launching", "running"],
      "play.phase.{}": ["checking", "applying", "launching"],
      "pages.{}.description": ["servers", "mods", "files", "repair", "crashes", "performance", "stats", "settings"],
      "pages.{}.emptyTitle": ["servers", "mods", "files", "repair", "crashes", "performance", "stats"],
      "pages.{}.emptyLine": ["servers", "mods", "files", "repair", "crashes", "performance", "stats"],
      "server.kind.{}": ["direct", "relay", "cdn_proxy", "private"],
      "settings.accent.{}": ["siren", "blue", "amber", "mint"],
      "settings.section.{}": ["general", "appearance", "paths", "cache", "sounds", "updates"],
      "profiles.builtin.{}": ["performance", "balanced", "cinematic"],
      "notify.{}": [
        "pureLevelChanged",
        "slotFree",
        "fivemUpdated",
        "crashDetected",
        "crashDetectedPlain",
        "change.multiple",
        "change.enforce_build",
        "change.endpoint",
        "change.server_version",
        "change.resources",
        "queue.joined",
        "queue.failed",
        "core.journal_recovered",
        "core.journal_recovery_incomplete",
        "core.session_revert_incomplete",
        "core.generic",
      ],
      "ready.unavailable.{}": ["noSource", "noFiveM", "error", "notEnforced"],
      "errors.{}": [
        "unknown",
        "core.game_running",
        "core.fivem_not_found",
        "core.invalid_target",
        "core.preflight_busy",
        "core.preflight_cancelled",
        "core.launch_failed",
        "core.game_not_started",
        "core.other",
      ],
      "languages.{}.native": ["en", "ar"],
    };
    const missing: string[] = [];
    for (const [pattern, ids] of Object.entries(families)) {
      for (const id of ids) {
        const key = pattern.replace("{}", id);
        if (!enKeys.has(key)) missing.push(key);
      }
    }
    expect(missing).toEqual([]);
  });
});
