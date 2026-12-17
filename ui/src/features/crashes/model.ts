import type { Tone } from "@/design";
import type { Confidence, CrashReport, CrashSummary, KbMatch, LoadedModule } from "./ipc.gen";

export const CONFIDENCE_TONE: Record<Confidence, Tone> = {
  confirmed: "danger",
  likely: "warn",
  unknown: "neutral",
};

export const CONFIDENCES: Confidence[] = ["confirmed", "likely", "unknown"];

/** Windows exception codes with a short, translated name (`exception.<key>`). */
const EXCEPTIONS: Record<string, string> = {
  "0xC0000005": "access_violation",
  "0xC00000FD": "stack_overflow",
  "0xC0000374": "heap_corruption",
  "0xC000001D": "illegal_instruction",
  "0xC0000096": "privileged_instruction",
  "0xC0000409": "stack_buffer_overrun",
  "0xC0000094": "integer_division",
  "0x80000003": "breakpoint",
  "0xE06D7363": "cpp_exception",
};

export const EXCEPTION_KEYS = Object.values(EXCEPTIONS);

export function exceptionKey(code: string | null | undefined): string | null {
  if (!code || !/^0x[0-9a-f]+$/i.test(code)) return null;
  return EXCEPTIONS[`0x${code.slice(2).toUpperCase()}`] ?? null;
}

type Translate = (key: string, opts?: Record<string, unknown>) => string;

interface TitleInput {
  summary: string;
  title_en?: string | null;
  title_ar?: string | null;
  exception_code?: string | null;
  module?: string | null;
}

/**
 * Title in the UI language: the KB title when a rule matched; otherwise a short translated
 * "Access violation in x.dll"; otherwise the backend's raw summary.
 */
export function crashTitle(c: TitleInput, lang: "en" | "ar", ct?: Translate): string {
  const kb = (lang === "ar" ? c.title_ar : c.title_en) ?? c.title_en;
  if (kb) return kb;
  const key = exceptionKey(c.exception_code);
  if (ct && key) {
    const exception = ct(`exception.${key}`);
    return c.module ? ct("timeline.rawTitle", { exception, module: c.module }) : exception;
  }
  return c.summary;
}

export function kbText(m: KbMatch, lang: "en" | "ar") {
  return lang === "ar" && m.ar.title ? m.ar : m.en;
}

/** Section that owns a fix id (`sys.*`, `perf.*`, `repair.*`, `mods.*`). See docs/requests/crash.md. */
export function fixRoute(fixId: string): "/repair" | "/performance" | "/mods" {
  const area = fixId.split(".")[0];
  if (area === "perf") return "/performance";
  if (area === "mods") return "/mods";
  return "/repair";
}

/** Local calendar day key (yyyy-mm-dd) for grouping the timeline. */
export function dayKey(ms: number): string {
  const d = new Date(ms);
  const p = (n: number) => n.toString().padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`;
}

export interface DayGroup {
  key: string;
  at: number;
  items: CrashSummary[];
}

/** Newest day first, newest crash first inside a day. Crashes without a time go last. */
export function groupByDay(list: CrashSummary[]): DayGroup[] {
  const sorted = [...list].sort((a, b) => (b.at ?? -1) - (a.at ?? -1));
  const groups: DayGroup[] = [];
  for (const c of sorted) {
    const key = c.at == null ? "unknown" : dayKey(c.at);
    const last = groups[groups.length - 1];
    if (last && last.key === key) last.items.push(c);
    else groups.push({ key, at: c.at ?? 0, items: [c] });
  }
  return groups;
}

export function countByConfidence(list: CrashSummary[]): Record<Confidence, number> {
  const out: Record<Confidence, number> = { confirmed: 0, likely: 0, unknown: 0 };
  for (const c of list) out[c.confidence] += 1;
  return out;
}

/** Modules worth showing: flagged ones (overlays, injectors, unknown third-party). */
export function flaggedModules(r: CrashReport): LoadedModule[] {
  return (r.dump?.modules ?? []).filter((m) => m.flag != null);
}

export const locale = (lang: "en" | "ar") => (lang === "ar" ? "ar-u-nu-latn" : "en-GB");

export function formatTime(ms: number | null, lang: "en" | "ar"): string {
  if (ms == null) return "—";
  return new Intl.DateTimeFormat(locale(lang), { hour: "2-digit", minute: "2-digit", hourCycle: "h23" }).format(ms);
}

export function formatDay(ms: number, lang: "en" | "ar", now = Date.now()): "today" | "yesterday" | string {
  if (dayKey(ms) === dayKey(now)) return "today";
  if (dayKey(ms) === dayKey(now - 86_400_000)) return "yesterday";
  return new Intl.DateTimeFormat(locale(lang), { weekday: "long", day: "numeric", month: "long" }).format(ms);
}

export function formatDateTime(ms: number | null, lang: "en" | "ar"): string {
  if (ms == null) return "—";
  return new Intl.DateTimeFormat(locale(lang), { dateStyle: "medium", timeStyle: "short", hourCycle: "h23" }).format(ms);
}

export const formatMb = (n: number) => Math.round(n).toLocaleString("en-US");

/** Crashes per session, two decimals at most. */
export const formatRate = (r: number | null) => (r == null ? "—" : (Math.round(r * 100) / 100).toString());
