import { listen } from "@tauri-apps/api/event";
import { isTauri } from "@/app/window";
import { displayName } from "@/lib/format";
import { commands as crashCommands } from "../crashes/ipc.gen";
import { commands as serverCommands, type ConnectionRecord } from "../servers/ipc.gen";
import {
  commands,
  type Bucket,
  type BuildAgg,
  type ClearReport,
  type ConnectionImport,
  type ConnectionImportReport,
  type CrashImport,
  type CrashesBreakdown,
  type EventFilter,
  type EventsPage,
  type ExportFormat,
  type ExportResult,
  type ImportReport,
  type PageReq,
  type PerfPoint,
  type Period,
  type ServerAgg,
  type Session,
  type StatsRange,
  type StatsStatus,
  type Summary,
} from "./ipc.gen";

/** Banner art of a server, from the servers section (its public `summaries` command). */
export interface ServerArtInfo {
  key: string;
  name: string;
  color: string;
  bannerUrl: string | null;
}

/** Everything the stats screens read or trigger (SYSTEM.md 2.7 commands). */
export interface StatsSource {
  /** "Now" of the data: the clock in the app, the fixture's time in the demo. */
  now(): number;
  status(): Promise<StatsStatus>;
  summary(range: StatsRange): Promise<Summary>;
  sessions(range: StatsRange): Promise<Session[]>;
  byServer(range: StatsRange): Promise<ServerAgg[]>;
  byPeriod(range: StatsRange, bucket: Bucket): Promise<Period>;
  byBuild(range: StatsRange): Promise<BuildAgg[]>;
  crashesBreakdown(range: StatsRange): Promise<CrashesBreakdown>;
  perfTrend(range: StatsRange): Promise<PerfPoint[]>;
  events(filter: EventFilter, page: PageReq): Promise<EventsPage>;
  exportStats(format: ExportFormat, range: StatsRange): Promise<ExportResult>;
  revealExport(path: string): Promise<void>;
  clear(): Promise<ClearReport>;
  /** Copies the crash section's history into stats (read-only on the crash side). */
  syncCrashes(): Promise<ImportReport>;
  /**
   * Backfills play history from the servers section's connection history (its public
   * `connections(since, until)`, which also holds stays read from FiveM's own logs). Idempotent.
   */
  syncConnections(): Promise<ConnectionImportReport>;
  serverArt(keys: string[]): Promise<ServerArtInfo[]>;
  /** Stats changed (`stats://updated`) or the crash section stored a crash (`crash://updated`). */
  subscribe(onStats: () => void, onCrash: () => void): () => void;
}

export const UPDATED_EVENT = "stats://updated";
export const CRASH_UPDATED_EVENT = "crash://updated";

/** Crash section rows → stats import rows. Rows without a time are skipped. */
export function toImports(rows: { id: string; at: number | null; signature: string; server_key?: string | null; server_name?: string | null; build?: number | null }[]): CrashImport[] {
  return rows
    .filter((r) => typeof r.at === "number" && Number.isFinite(r.at))
    .map((r) => ({
      crash_id: r.id,
      at: Math.round(r.at as number),
      signature: r.signature || null,
      server_key: r.server_key ?? null,
      server_name: r.server_name ?? null,
      build: r.build ?? null,
      profile_id: null,
      mods: [],
    }));
}

/** servers' connection history → stats import rows. Live (still open) stays are left out. */
export function toConnectionImports(rows: ConnectionRecord[]): ConnectionImport[] {
  return rows
    .filter((r) => r.disconnected_at != null)
    .map((r) => ({
      connected_at: r.connected_at,
      disconnected_at: r.disconnected_at ?? null,
      reason: r.reason ?? null,
      endpoint: r.endpoint ?? null,
      server_key: r.server_key ?? null,
      server_name: r.server_name ?? null,
      build: r.build ?? null,
    }));
}

function listenAll(events: [string, () => void][]): () => void {
  const stops: (() => void)[] = [];
  let cancelled = false;
  for (const [name, cb] of events) {
    void listen(name, () => cb()).then((un) => {
      if (cancelled) un();
      else stops.push(un);
    });
  }
  return () => {
    cancelled = true;
    for (const s of stops) s();
  };
}

function tauriSource(): StatsSource {
  return {
    now: () => Date.now(),
    status: () => commands.status(),
    summary: (r) => commands.summary(r),
    sessions: (r) => commands.sessions(r),
    byServer: (r) => commands.byServer(r),
    byPeriod: (r, b) => commands.byPeriod(r, b),
    byBuild: (r) => commands.byBuild(r),
    crashesBreakdown: (r) => commands.crashesBreakdown(r),
    perfTrend: (r) => commands.perfTrend(r),
    events: (f, p) => commands.events(f, p),
    exportStats: (f, r) => commands.export(f, r),
    revealExport: async (path) => {
      await commands.revealExport(path);
    },
    clear: () => commands.clear(),
    async syncCrashes() {
      const rows = await crashCommands.list("all");
      return commands.importCrashes(toImports(rows));
    },
    async syncConnections() {
      const rows = await serverCommands.connections(0, Date.now());
      return commands.importConnections(toConnectionImports(rows));
    },
    async serverArt(keys) {
      if (keys.length === 0) return [];
      const views = await serverCommands.summaries(keys);
      return views.map((v) => ({ key: v.server.key, name: displayName({ project_name: v.server.project_name ?? null, name_plain: v.server.name_plain }), color: v.color, bannerUrl: v.server.banner_url ?? null }));
    },
    subscribe: (onStats, onCrash) =>
      listenAll([
        [UPDATED_EVENT, onStats],
        [CRASH_UPDATED_EVENT, onCrash],
      ]),
  };
}

let cached: Promise<StatsSource> | null = null;

/** Real IPC inside Tauri; demo data in a plain browser (Vite dev, screenshots). The demo
 *  fixture is a separate chunk that the app never loads. */
export function statsSource(): Promise<StatsSource> {
  cached ??= isTauri() ? Promise.resolve(tauriSource()) : import("./mock").then((m) => m.createMockStatsSource());
  return cached;
}
