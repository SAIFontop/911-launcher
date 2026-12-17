import type { Tone } from "@/design";
import type { FileKind, FileState, Impact, Text, VsKeyDef, VsSchema } from "./ipc.gen";

/** Same rules as `l911_files::text::FileKind::of`. */
export function kindOf(path: string): FileKind {
  const name = path.slice(Math.max(path.lastIndexOf("\\"), path.lastIndexOf("/")) + 1).toLowerCase();
  if (name === "visualsettings.dat") return "visual_settings";
  const ext = name.includes(".") ? name.slice(name.lastIndexOf(".") + 1) : "";
  switch (ext) {
    case "xml":
      return "xml";
    case "meta":
      return "meta";
    case "ini":
      return "ini";
    case "cfg":
      return "cfg";
    case "json":
      return "json";
    case "lua":
      return "lua";
    case "js":
    case "ts":
    case "mjs":
      return "js";
    case "rpf":
      return "rpf";
    case "txt":
    case "log":
    case "md":
    case "po":
    case "gitignore":
    case "cmd":
    case "bat":
    case "html":
    case "css":
    case "fx":
    case "fxh":
    case "dat":
    case "csv":
    case "gamelog":
      return "text";
    case "ytd":
    case "ydr":
    case "yft":
    case "ydd":
    case "ymap":
    case "ytyp":
    case "ymt":
    case "ybn":
    case "ynv":
    case "ycd":
    case "awc":
    case "gxt2":
    case "ypt":
    case "ynd":
      return "gta_resource";
    default:
      return "binary";
  }
}

const LANG: Partial<Record<FileKind, string>> = {
  xml: "xml",
  meta: "xml",
  ini: "ini",
  cfg: "cfg",
  visual_settings: "visualsettings",
  json: "json",
  lua: "lua",
  js: "javascript",
};
export const languageOf = (path: string) => LANG[kindOf(path)] ?? "plaintext";
export const isTexty = (k: FileKind | null | undefined) => !!k && k !== "rpf" && k !== "gta_resource" && k !== "binary";

export const STATE_TONE: Record<FileState, Tone> = {
  original: "ok",
  modified: "warn",
  missing: "danger",
  foreign: "blue",
  corrupt: "danger",
  managed: "ok",
};

export const IMPACT_TONE: Record<Impact, Tone> = { none: "neutral", low: "ok", medium: "blue", high: "warn", very_high: "danger" };

export const baseName = (p: string) => p.slice(Math.max(p.lastIndexOf("\\"), p.lastIndexOf("/")) + 1);
export const dirName = (p: string) => p.slice(0, Math.max(p.lastIndexOf("\\"), p.lastIndexOf("/")));

/** Localised schema text (Arabic falls back to English). */
export const tx = (t: Text | null | undefined, lang: string) => (t ? (lang === "ar" && t.ar) || t.en : "");

export function formatBytes(n: number | null | undefined, lang = "en"): string {
  if (n == null) return "—";
  const u = ["B", "KB", "MB", "GB"];
  let v = n;
  let i = 0;
  while (v >= 1024 && i < u.length - 1) {
    v /= 1024;
    i++;
  }
  const num = new Intl.NumberFormat(lang, { maximumFractionDigits: i === 0 || v >= 100 ? 0 : 1 }).format(v);
  return `${num} ${u[i]}`;
}

/** "12 min ago" style, in the UI language. */
export function relativeTime(ms: number, lang = "en", now = Date.now()): string {
  const rtf = new Intl.RelativeTimeFormat(lang, { numeric: "auto", style: "short" });
  const s = Math.round((ms - now) / 1000);
  const abs = Math.abs(s);
  if (abs < 60) return rtf.format(s, "second");
  if (abs < 3600) return rtf.format(Math.round(s / 60), "minute");
  if (abs < 86_400) return rtf.format(Math.round(s / 3600), "hour");
  return rtf.format(Math.round(s / 86_400), "day");
}

export const formatTime = (ms: number, lang = "en") =>
  new Intl.DateTimeFormat(lang, { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" }).format(ms);

/* ---------------- visualsettings helpers ---------------- */

export interface VsRange {
  min: number;
  max: number;
  step: number;
  safe?: [number, number];
}

/** Explicit safe range, else `[0, shipped × factor]` for positive shipped values (same as the backend). */
export function vsSafe(def: VsKeyDef | undefined, schema: VsSchema): [number, number] | undefined {
  if (!def) return undefined;
  if (def.safe_min != null && def.safe_max != null) return [def.safe_min, def.safe_max];
  const d = def.default;
  if (d != null && d > 0) return [0, d * (schema.default_safe_factor ?? 3)];
  return undefined;
}

/** Slider bounds that always contain the current value, the shipped value and the safe band. */
export function vsRange(value: number, def: VsKeyDef | undefined, schema: VsSchema): VsRange {
  const safe = vsSafe(def, schema);
  const d = def?.default ?? value;
  const span = Math.max(Math.abs(value), Math.abs(d), safe ? Math.abs(safe[1]) : 0, 1);
  let min = Math.min(0, value, d, safe?.[0] ?? 0);
  let max = Math.max(value, d, safe ? safe[1] * 1.25 : span * 2);
  if (min < 0) min = Math.min(min, -span);
  if (max === min) max = min + 1;
  const width = max - min;
  const step = width <= 2 ? 0.001 : width <= 20 ? 0.01 : width <= 200 ? 0.1 : 1;
  return { min, max, step, safe };
}

/** Number → the short form the game files use (no trailing zeros, max 4 decimals). */
export function formatNumber(v: number): string {
  return Number.isInteger(v) ? String(v) : String(Number(v.toFixed(4)));
}

export function decimalsFor(step: number): number {
  return step >= 1 ? 0 : Math.min(4, Math.ceil(-Math.log10(step)));
}

/** Files that have a visual editor. */
export function visualKindOf(path: string): import("./ipc.gen").VisualKind | null {
  switch (baseName(path).toLowerCase()) {
    case "gta5_settings.xml":
      return "gta5_settings";
    case "visualsettings.dat":
      return "visualsettings";
    case "fivem.cfg":
      return "fivem_cfg";
    case "citizenfx.ini":
      return "citizenfx_ini";
    default:
      return null;
  }
}
