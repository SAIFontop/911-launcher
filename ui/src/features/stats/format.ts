import type { Bucket, EndReason, FactorRow, StatsRange } from "./ipc.gen";
import type { Tr } from "./strings";

export const RANGES: StatsRange[] = ["week", "month", "quarter", "year", "all"];

/** Days for short windows, weeks for long ones. */
export const bucketFor = (r: StatsRange): Bucket => (r === "year" || r === "all" ? "week" : "day");

/** "38h 12m", "45m", "<1m". */
export function formatDuration(seconds: number, tr: Tr): string {
  const s = Math.max(0, Math.round(seconds));
  if (s < 60) return tr("dur.lt1m");
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  if (h === 0) return tr("dur.m", { m });
  if (m === 0 || h >= 100) return tr("dur.h", { h });
  return tr("dur.hm", { h, m });
}

/** Hours and minutes as separate parts for the big play-time number. */
export function durationParts(seconds: number): { h: number; m: number } {
  const s = Math.max(0, Math.round(seconds));
  return { h: Math.floor(s / 3600), m: Math.floor((s % 3600) / 60) };
}

/** Relative change in %, `null` when there is nothing to compare with. */
export function deltaPct(cur: number | null | undefined, prev: number | null | undefined): number | null {
  if (cur == null || prev == null || prev <= 0) return null;
  return Math.round(((cur - prev) / prev) * 100);
}

export const locale = (lang: "en" | "ar") => (lang === "ar" ? "ar-SA-u-nu-latn" : "en-GB");

export function formatDate(ms: number, lang: "en" | "ar", opts: Intl.DateTimeFormatOptions = { day: "numeric", month: "short" }): string {
  return new Intl.DateTimeFormat(locale(lang), opts).format(new Date(ms));
}

export function formatClock(ms: number, lang: "en" | "ar"): string {
  return new Intl.DateTimeFormat(locale(lang), { hour: "2-digit", minute: "2-digit", hour12: false }).format(new Date(ms));
}

/** Local day key for grouping (YYYY-MM-DD). */
export function dayKey(ms: number): string {
  const d = new Date(ms);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

/** "today" / "yesterday" / a date, relative to `now`. */
export function relativeDay(ms: number, now: number): "today" | "yesterday" | null {
  if (dayKey(ms) === dayKey(now)) return "today";
  if (dayKey(ms) === dayKey(now - 86_400_000)) return "yesterday";
  return null;
}

export const END_REASONS: EndReason[] = ["exit", "crash", "server_change", "disconnect", "lost"];

/** Crashes per session over the whole breakdown: the baseline a factor is compared with. */
export function baselineRate(crashes: number, sessions: number): number {
  return sessions > 0 ? crashes / sessions : 0;
}

/** A factor clearly above the baseline (≥ 1.5× and at least 2 crashes) is called out. */
export function isAbove(row: FactorRow, baseline: number): boolean {
  return row.crashes >= 2 && row.sessions > 0 && baseline > 0 && (row.rate ?? 0) >= baseline * 1.5;
}

export function formatRate(rate: number): string {
  return rate >= 1 ? rate.toFixed(1) : rate.toFixed(2);
}

/** Windows exit codes read best as unsigned hex (`0xC0000005`). */
export function exitCodeHex(code: number): string {
  return `0x${(code >>> 0).toString(16).toUpperCase().padStart(8, "0")}`;
}

/** Short, user-facing detail of a logged event (`payload_json` is the event's `data`). */
export function eventDetail(kind: string, payloadJson: string): string {
  let p: Record<string, unknown>;
  try {
    p = JSON.parse(payloadJson) ?? {};
  } catch {
    return "";
  }
  const s = (k: string) => (typeof p[k] === "string" || typeof p[k] === "number" ? String(p[k]) : "");
  switch (kind) {
    case "GameStarted":
      return p.build ? `b${s("build")}` : "";
    case "GameExited":
      return typeof p.exit_code === "number" && p.exit_code !== 0 ? exitCodeHex(p.exit_code) : "";
    case "ServerConnected":
      return s("server_name") || s("endpoint");
    case "ServerDisconnected":
      return s("reason") || s("endpoint");
    case "JoinRequested":
      return s("target");
    case "PreflightStep":
      return `${s("step")} · ${s("status")}`;
    case "CrashDetected":
      return s("module") || s("summary");
    case "ModChanged":
      return `${s("mod_id")} · ${s("kind")}`;
    case "ProfileActivated":
      return s("profile_id");
    case "TweakChanged":
      return `${s("tweak_id")} · ${p.applied ? "+" : "−"}`;
    case "BackupCreated":
      return s("reason");
    case "GameFileChanged":
      return s("path").split(/[\\/]/).slice(-2).join("/");
    case "RepairCompleted":
      return s("fix_id");
    case "FiveMUpdated":
      return s("new_version");
    case "Notify":
      return s("title");
    default:
      return "";
  }
}
