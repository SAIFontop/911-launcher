import { MOCK_SERVERS } from "@/lib/mock/servers";
import { displayName } from "@/lib/format";
import demoJson from "./demo.gen.json";
import type {
  Bucket,
  BuildAgg,
  CrashesBreakdown,
  EventsPage,
  PerfPoint,
  Period,
  ServerAgg,
  Session,
  StatsRange,
  StatsStatus,
  Summary,
} from "./ipc.gen";
import type { StatsSource } from "./source";

/**
 * Browser data for the stats screens (Vite dev, screenshots). `demo.gen.json` is produced by
 * `cargo run -p l911-stats --example demo_data -- ui/src/features/stats/demo.gen.json`: synthetic
 * events fed through the real recorder, so these are the real commands' answers.
 * `localStorage["l911.stats.mock"] = "empty"` shows a fresh install.
 */
interface RangeData {
  summary: Summary;
  sessions: Session[];
  by_server: ServerAgg[];
  by_period: { day: Period; week: Period; default: Bucket };
  by_build: BuildAgg[];
  crashes_breakdown: CrashesBreakdown;
  perf_trend: PerfPoint[];
}
interface DemoDoc {
  now: number;
  status: StatsStatus;
  ranges: Record<StatsRange, RangeData>;
  events: EventsPage;
}
const demo = demoJson as unknown as DemoDoc;

const empty = () => typeof localStorage !== "undefined" && localStorage.getItem("l911.stats.mock") === "empty";
const wait = <T,>(v: T, ms = 120) => new Promise<T>((r) => setTimeout(() => r(structuredClone(v)), ms));

function emptySummary(range: StatsRange, now: number): Summary {
  return {
    range,
    since: null,
    until: now,
    play_s: 0,
    prev_play_s: null,
    sessions: 0,
    prev_sessions: null,
    game_runs: 0,
    servers: 0,
    crashes: 0,
    longest_s: 0,
    avg_session_s: 0,
    avg_fps: null,
    low1: null,
    avg_ping: null,
    prev_avg_fps: null,
    streak: { sessions: 0, play_s: 0, last_crash_at: null, best: 0, recent: [] },
    first_at: null,
    last_at: null,
    top_server: null,
    live: null,
  };
}

export function createMockStatsSource(): StatsSource {
  const now = demo.now;
  const r = (range: StatsRange) => demo.ranges[range];
  let cleared = false;
  const off = () => empty() || cleared;
  return {
    now: () => now,
    status: () =>
      wait(
        off()
          ? ({ recording: true, live: null, sessions: 0, events: 0, crashes: 0, imported_crashes: 0, first_at: null } satisfies StatsStatus)
          : ({ ...demo.status, recording: true } satisfies StatsStatus),
      ),
    summary: (range) => wait(off() ? emptySummary(range, now) : r(range).summary),
    sessions: (range) => wait(off() ? [] : r(range).sessions),
    byServer: (range) => wait(off() ? [] : r(range).by_server),
    byPeriod: (range, bucket: Bucket) => wait(off() ? ({ bucket, points: [] } satisfies Period) : r(range).by_period[bucket]),
    byBuild: (range) => wait(off() ? [] : r(range).by_build),
    crashesBreakdown: (range) =>
      wait(off() ? { total: 0, in_sessions: 0, by_server: [], by_profile: [], by_mod: [], by_build: [] } : r(range).crashes_breakdown),
    perfTrend: (range) => wait(off() ? [] : r(range).perf_trend),
    events: (filter, page) => {
      const all = off() ? [] : demo.events.rows;
      const rows = all.filter((e) => (filter.kinds ?? []).length === 0 || (filter.kinds ?? []).includes(e.kind));
      return wait({ rows: rows.slice(page.offset, page.offset + page.limit), total: rows.length, kinds: off() ? [] : demo.events.kinds });
    },
    exportStats: (format) => wait({ path: `C:\\Users\\you\\AppData\\Local\\911Launcher\\exports\\911-stats-demo.${format}`, bytes: 48_213, sessions: 30 }, 300),
    revealExport: () => wait(undefined),
    clear: () => {
      cleared = true;
      return wait({ sessions: demo.status.sessions, events: demo.status.events, crashes: demo.status.crashes });
    },
    syncCrashes: () => wait({ received: 9, added: 0, linked: 0, updated: 0 }),
    syncConnections: () => wait({ received: 0, added: 0, skipped: 0, crashes_linked: 0 }),
    serverArt: (keys) =>
      wait(
        MOCK_SERVERS.filter((s) => keys.includes(s.server.key)).map((s) => ({ key: s.server.key, name: displayName(s.server), color: s.color, bannerUrl: s.server.banner_url })),
      ),
    subscribe: () => () => {},
  };
}
