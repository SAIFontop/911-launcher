import type { Tone } from "@/design";
import type { CheckResult, ScanReport, Severity } from "./ipc.gen";
import type { Translate } from "./strings";

/** Most severe first (the order results are grouped in). */
export const SEVERITIES: Severity[] = ["error", "warning", "info", "ok"];

export const SEVERITY_TONE: Record<Severity, Tone> = {
  error: "danger",
  warning: "warn",
  info: "blue",
  ok: "ok",
};

/**
 * Every state each check can report (crates/l911-repair/src/checks.rs). Text for a result is
 * `checks.<id>.<state>`, or `state.<state>` for the states any check can end in.
 */
export const CHECK_STATES: Record<string, string[]> = {
  "fivem.installed": ["ok", "not_found", "no_exe"],
  "fivem.integrity": ["ok", "ok_hashed", "extras", "bad", "no_manifest"],
  "fivem.ini": ["ok", "missing", "no_ivpath", "bad_ivpath"],
  "gta.path": ["ok", "missing", "invalid", "cl2_invalid"],
  "gta.builds": ["ok", "none", "default_unsupported"],
  "config.gta5_settings": ["ok", "missing", "malformed", "out_of_range"],
  "config.fivem_cfg": ["ok", "missing", "empty", "broken"],
  "mods.broken": ["ok", "no_mods", "broken"],
  "mods.conflicts": ["delegated", "ok", "conflicts"],
  "cache.size": ["ok", "ok_full", "over_limit", "full_over_limit"],
  "cache.corrupt": ["ok", "corrupt", "stale_unconfirmed"],
  "sys.disk": ["ok", "low", "critical"],
  "sys.ram": ["ok", "low_ram", "no_pagefile", "small_pagefile"],
  "sys.gpu_driver": ["ok", "old", "no_date"],
  "sys.vcredist": ["ok", "missing"],
  "sys.dotnet10": ["ok", "missing"],
  "sys.conflicting_software": ["ok", "found"],
  "net.dns": ["ok", "partial", "failed"],
  "net.cfx": ["ok", "partial", "unreachable"],
  "net.loss": ["ok", "loss", "unreachable", "no_server", "not_direct", "unresolved"],
};

/** States shared by every check (timeouts, skips, probe failures). */
export const GENERIC_STATES = ["failed", "timeout", "skipped_running", "skipped_no_fivem", "unknown"];

/** Fix ids repair applies itself with "Repair all" (`fixes::FIX_ALL`). */
export const FIX_ALL = ["repair.restore_fivem_files", "repair.ini_path", "repair.gta5_settings", "repair.fivem_cfg"];

/** Fixes owned by another section (`fixes::CATALOGUE` `route(..)`): they open that section with `?fix=`. */
export const FIX_ROUTES: Record<string, string> = {
  "perf.lower_settings": "/performance",
  "perf.lower_textures": "/performance",
  "perf.vram_guard": "/performance",
  "perf.close_apps": "/performance",
  "mods.review": "/mods",
  "settings.paths": "/settings",
};

export function checkName(id: string, tr: Translate): string {
  return tr(`checks.${id}.name`, { defaultValue: id });
}

/** One short line for a result, in the UI language, from its state and params. */
export function checkLine(r: Pick<CheckResult, "id" | "state" | "params">, tr: Translate): string {
  const params: Record<string, unknown> = { ...r.params };
  if (params.count != null) params.count = Number(params.count);
  const own = CHECK_STATES[r.id]?.includes(r.state);
  const key = own ? `checks.${r.id}.${r.state}` : GENERIC_STATES.includes(r.state) ? `state.${r.state}` : null;
  return key ? tr(key, { ...params, interpolation: { escapeValue: false } }) : r.state;
}

/** Longer explanation lines for a result (conflicting software reasons, in the UI language). */
export function checkDetails(r: CheckResult, lang: "en" | "ar"): string[] {
  const list = r.params[`list_${lang}`] ?? r.params.list_en;
  return list ? list.split("\n").filter(Boolean) : [];
}

export interface SeverityGroup {
  severity: Severity;
  items: CheckResult[];
}

export function groupBySeverity(results: CheckResult[]): SeverityGroup[] {
  return SEVERITIES.map((severity) => ({ severity, items: results.filter((r) => r.severity === severity) })).filter((g) => g.items.length > 0);
}

/** The report to show: the most recent of the last quick and full scans. */
export function latestReport(a?: ScanReport | null, b?: ScanReport | null): ScanReport | null {
  if (!a) return b ?? null;
  if (!b) return a;
  return a.finished_at >= b.finished_at ? a : b;
}

/** Fix ids "Repair all" would run for this report. */
export function fixAllCandidates(report: ScanReport | null): string[] {
  if (!report) return [];
  const ids = new Set<string>();
  for (const r of report.results) if (r.severity !== "ok") for (const f of r.fixes) if (FIX_ALL.includes(f)) ids.add(f);
  return [...ids];
}

/**
 * What `plugin:l911-mods|health` returns (mods commit 9eae24e, docs/requests/mods.md "For repair").
 * `reason`: `missing` | `changed` | `payload_missing`; `target` = display path of the first failing file.
 */
export interface ModsHealth {
  broken: { mod_id: string; name: string; reason: string; target?: string | null }[];
  unresolved_conflicts: number;
}

/**
 * `mods.conflicts` is owned by the mods section. With its health data the row gets a real state;
 * without it (mods not ready) the row says "checked in Mods" and does not count as a note.
 */
export function mergeModsHealth(report: ScanReport, health: ModsHealth | null): ScanReport {
  const results = report.results.map((r) => {
    if (r.id === "mods.conflicts") {
      if (!health) return { ...r, severity: "ok" as Severity, state: "delegated" };
      return health.unresolved_conflicts > 0
        ? { ...r, severity: "warning" as Severity, state: "conflicts", params: { count: String(health.unresolved_conflicts) }, fixes: ["mods.review"] }
        : { ...r, severity: "ok" as Severity, state: "ok", fixes: [] };
    }
    if (r.id === "mods.broken" && health && health.broken.length > 0 && r.severity === "ok") {
      return {
        ...r,
        severity: "warning" as Severity,
        state: "broken",
        params: { count: String(health.broken.length) },
        evidence: health.broken.map((b) => `${b.name}: ${b.reason}${b.target ? ` (${b.target})` : ""}`),
        fixes: ["mods.review"],
      };
    }
    return r;
  });
  const sorted = [...results].sort((a, b) => SEVERITIES.indexOf(a.severity) - SEVERITIES.indexOf(b.severity));
  const counts = { ok: 0, info: 0, warning: 0, error: 0 };
  for (const r of sorted) counts[r.severity] += 1;
  return { ...report, results: sorted, counts };
}

export function formatBytes(bytes: number, lang: "en" | "ar" = "en"): string {
  const nf = (n: number, digits: number) => n.toLocaleString(lang === "ar" ? "ar-u-nu-latn" : "en", { maximumFractionDigits: digits });
  const unit = lang === "ar" ? { B: "بايت", KB: "ك.ب", MB: "ميغا", GB: "غيغا" } : { B: "B", KB: "KB", MB: "MB", GB: "GB" };
  if (bytes >= 1024 ** 3) return `${nf(bytes / 1024 ** 3, 1)} ${unit.GB}`;
  if (bytes >= 1024 ** 2) return `${nf(bytes / 1024 ** 2, bytes >= 100 * 1024 ** 2 ? 0 : 1)} ${unit.MB}`;
  if (bytes >= 1024) return `${nf(bytes / 1024, 0)} ${unit.KB}`;
  return `${bytes} ${unit.B}`;
}

export function formatWhen(ms: number, lang: "en" | "ar"): string {
  const d = new Date(ms);
  const sameDay = new Date().toDateString() === d.toDateString();
  const locale = lang === "ar" ? "ar-u-nu-latn" : "en";
  return sameDay
    ? d.toLocaleTimeString(locale, { hour: "2-digit", minute: "2-digit" })
    : d.toLocaleString(locale, { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
}
