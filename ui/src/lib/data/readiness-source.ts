import { listen } from "@tauri-apps/api/event";
import { commands as core, L911_EVENT, type CoreEvent, type FiveMPaths } from "../ipc/core.gen";
import type { ReadinessItem, ServerSummary } from "../models";
import { commands as perf, type VramEstimate } from "../../features/performance/ipc.gen";
import { commands as crash, type CrashSummary } from "../../features/crashes/ipc.gen";
import { commands as mods, type CompatReport } from "../../features/mods/ipc.gen";
import { commands as repair, type CacheInfo } from "../../features/repair/ipc.gen";
import type { DataSource } from "./source";

const GB = 1024;

/** Build line: the server's enforced build against the builds the installed FiveM supports. */
export function buildItem(server: ServerSummary["server"] | null, paths: FiveMPaths | null): ReadinessItem {
  if (!paths) return { id: "build", status: "unknown", params: {}, reason: "noFiveM" };
  const enforced = server?.enforce_build ?? null;
  if (enforced === null) {
    const fallback = paths.default_build ?? paths.builds.at(-1) ?? null;
    return fallback === null
      ? { id: "build", status: "unknown", params: {}, reason: "notEnforced" }
      : { id: "build", status: "ok", params: { build: fallback }, reason: "notEnforced" };
  }
  return { id: "build", status: paths.builds.includes(enforced) ? "ok" : "warn", params: { build: enforced } };
}

/** VRAM line from the perf section's estimate for the current GTA settings. */
export function vramItem(est: VramEstimate | null): ReadinessItem {
  if (!est || !est.budget_mb) return { id: "vram", status: "unknown", params: {}, reason: est ? "noSource" : "error" };
  const pct = est.usage_pct ?? (est.total_mb / est.budget_mb) * 100;
  return {
    id: "vram",
    status: pct >= 100 ? "danger" : pct >= 85 ? "warn" : "ok",
    params: { used: (est.total_mb / GB).toFixed(1), total: (est.budget_mb / GB).toFixed(1) },
  };
}

/** Crashes on this server in the last week; two or more with one signature = danger. */
export function crashesItem(serverKey: string, rows: CrashSummary[] | null): ReadinessItem {
  if (!rows) return { id: "crashes", status: "unknown", params: {}, reason: "error" };
  const here = rows.filter((r) => r.server_key === serverKey);
  const bySig = new Map<string, number>();
  for (const r of here) bySig.set(r.signature, (bySig.get(r.signature) ?? 0) + 1);
  const repeated = Math.max(0, ...bySig.values());
  if (repeated >= 2) return { id: "crashes", status: "danger", params: { count: repeated } };
  return { id: "crashes", status: here.length > 0 ? "warn" : "ok", params: { count: here.length } };
}

/** A section call that failed: `core.fivem_not_found` has its own message, anything else is "could not be checked". */
export type Failed = { failed: string };
type Unavailable = NonNullable<ReadinessItem["reason"]>;
const unavailable = (f: Failed): Unavailable => (f.failed === "core.fivem_not_found" ? "noFiveM" : "error");

/** Mods line from `l911-mods compat`: blocked mods pause for the session (warn); unresolved overlaps = danger. */
export function modsItem(report: CompatReport | Failed, level: number): ReadinessItem {
  if ("failed" in report) return { id: "mods", status: "unknown", params: { level }, reason: unavailable(report) };
  const params = { level: report.pure_level, count: report.blocked.length };
  if (report.conflicts > 0) return { id: "mods", status: "danger", params };
  return { id: "mods", status: report.blocked.length > 0 ? "warn" : "ok", params };
}

export function formatSize(bytes: number): string {
  const mb = bytes / (1024 * 1024);
  if (mb < 1) return "<1 MB";
  return mb < GB ? `${Math.round(mb)} MB` : `${(mb / GB).toFixed(1)} GB`;
}

/** Cache line from `l911-repair cache_info` (light folders): over the limit, preflight runs a light clean first. */
export function cacheItem(info: CacheInfo | Failed): ReadinessItem {
  if ("failed" in info) return { id: "cache", status: "unknown", params: {}, reason: unavailable(info) };
  const over = info.limit_bytes > 0 && info.size_bytes > info.limit_bytes;
  return { id: "cache", status: over ? "warn" : "ok", params: { size: formatSize(info.size_bytes), limit: formatSize(info.limit_bytes) } };
}

const settle = <T,>(p: Promise<T>): Promise<T | null> => p.catch(() => null);
const attempt = <T,>(p: Promise<T>): Promise<T | Failed> =>
  p.catch((e: unknown) => ({ failed: e && typeof e === "object" && "code" in e ? String((e as { code: unknown }).code) : "unknown" }));

/** Core events after which the Mods or Cache line may read differently. */
const STALE_ON: ReadonlySet<CoreEvent["type"]> = new Set(["ModChanged", "ProfileActivated", "RepairCompleted", "GameExited"]);

/**
 * Calls `onStale` (debounced) when mods or the cache change: core `ModChanged` / `ProfileActivated` /
 * `RepairCompleted` / `GameExited`, mods `mods://active-set` (the `ModsActiveSet` contract). Returns unsubscribe.
 */
export function watchReadiness(onStale: () => void, waitMs = 400): () => void {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const poke = () => {
    clearTimeout(timer);
    timer = setTimeout(onStale, waitMs);
  };
  const offs = [
    listen<CoreEvent>(L911_EVENT, ({ payload }) => STALE_ON.has(payload.type) && poke()),
    listen("mods://active-set", poke),
  ];
  return () => {
    clearTimeout(timer);
    for (const off of offs) void off.then((f) => f()).catch(() => {});
  };
}

/**
 * Real READY panel (PLAN.md 3.0). Each line asks the section that owns it; a call that fails shows
 * its line as `unknown` (dimmed, "not checked") instead of guessing.
 */
export function createReadinessSource(getServer: (key: string) => Promise<ServerSummary | null>): DataSource["readiness"] {
  return {
    async check(serverKey) {
      // compat needs the server's pureLevel; everything else runs alongside.
      const entryP = settle(getServer(serverKey));
      const levelOf = (e: ServerSummary | null) => e?.server.pure_level ?? 0;
      const [entry, status, vram, crashes, compat, cache] = await Promise.all([
        entryP,
        settle(core.coreStatus()),
        settle(perf.vramEstimate()),
        settle(crash.list("week")),
        entryP.then((e) => attempt(mods.compat(levelOf(e), serverKey))),
        attempt(repair.cacheInfo(null)),
      ]);
      const server = entry?.server ?? null;
      const level = levelOf(entry);
      return [
        buildItem(server, status?.paths ?? null),
        modsItem(compat, level),
        cacheItem(cache),
        vramItem(vram),
        crashesItem(serverKey, crashes),
      ];
    },
  };
}
