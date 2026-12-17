import { keepPreviousData, useInfiniteQuery, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import type { Bucket, EventFilter, ExportFormat, StatsRange } from "./ipc.gen";
import { statsSource } from "./source";

export const statsKeys = {
  all: ["stats"] as const,
  status: ["stats", "status"] as const,
  summary: (r: StatsRange) => ["stats", "summary", r] as const,
  sessions: (r: StatsRange) => ["stats", "sessions", r] as const,
  byServer: (r: StatsRange) => ["stats", "by_server", r] as const,
  byPeriod: (r: StatsRange, b: Bucket) => ["stats", "by_period", r, b] as const,
  byBuild: (r: StatsRange) => ["stats", "by_build", r] as const,
  crashes: (r: StatsRange) => ["stats", "crashes", r] as const,
  perf: (r: StatsRange) => ["stats", "perf", r] as const,
  events: (f: EventFilter) => ["stats", "events", f] as const,
  art: (keys: string[]) => ["stats", "art", ...keys] as const,
};

let synced = false;

/** Keeps the page current: refetch on `stats://updated`; backfill play history from the servers'
 *  connection history each time the page opens (idempotent); pull the crash section's history once
 *  per app run and again whenever it stores a crash. Connections go first so imported crashes
 *  find their session. */
export function useStatsLive() {
  const qc = useQueryClient();
  useEffect(() => {
    let stop: (() => void) | null = null;
    let gone = false;
    const refresh = () => void qc.invalidateQueries({ queryKey: statsKeys.all });
    const syncConnections = async () => {
      const src = await statsSource();
      try {
        const rep = await src.syncConnections();
        if (rep.added > 0) refresh();
      } catch {
        // The servers section is optional for stats: without it only live sessions are counted.
      }
    };
    const sync = async () => {
      const src = await statsSource();
      try {
        const rep = await src.syncCrashes();
        if (rep.added > 0 || rep.updated > 0) refresh();
      } catch {
        // The crash section is optional for stats: without it only live crashes are counted.
      }
    };
    void statsSource().then((src) => {
      if (gone) return;
      stop = src.subscribe(refresh, () => void sync());
      void syncConnections().then(() => {
        if (!synced && !gone) {
          synced = true;
          void sync();
        }
      });
    });
    return () => {
      gone = true;
      stop?.();
    };
  }, [qc]);
}

const opts = { placeholderData: keepPreviousData } as const;

export const useNow = () => useQuery({ queryKey: ["stats", "now"], queryFn: async () => (await statsSource()).now(), staleTime: 0 });

export const useStatus = () =>
  useQuery({
    queryKey: statsKeys.status,
    queryFn: async () => (await statsSource()).status(),
    // A live session's duration keeps growing.
    refetchInterval: (q) => (q.state.data?.live ? 30_000 : false),
  });

export const useSummary = (r: StatsRange) => useQuery({ queryKey: statsKeys.summary(r), queryFn: async () => (await statsSource()).summary(r), ...opts });
export const useSessions = (r: StatsRange) => useQuery({ queryKey: statsKeys.sessions(r), queryFn: async () => (await statsSource()).sessions(r), ...opts });
export const useByServer = (r: StatsRange) => useQuery({ queryKey: statsKeys.byServer(r), queryFn: async () => (await statsSource()).byServer(r), ...opts });
export const useByPeriod = (r: StatsRange, b: Bucket) =>
  useQuery({ queryKey: statsKeys.byPeriod(r, b), queryFn: async () => (await statsSource()).byPeriod(r, b), ...opts });
export const useByBuild = (r: StatsRange) => useQuery({ queryKey: statsKeys.byBuild(r), queryFn: async () => (await statsSource()).byBuild(r), ...opts });
export const useCrashes = (r: StatsRange) => useQuery({ queryKey: statsKeys.crashes(r), queryFn: async () => (await statsSource()).crashesBreakdown(r), ...opts });
export const usePerfTrend = (r: StatsRange) => useQuery({ queryKey: statsKeys.perf(r), queryFn: async () => (await statsSource()).perfTrend(r), ...opts });

/** Banners for the given servers (servers section). */
export const useServerArt = (keys: string[]) =>
  useQuery({
    queryKey: statsKeys.art(keys),
    queryFn: async () => (await statsSource()).serverArt(keys),
    enabled: keys.length > 0,
    staleTime: 5 * 60_000,
    ...opts,
  });

export const EVENTS_PAGE = 60;

export const useEvents = (filter: EventFilter, enabled: boolean) =>
  useInfiniteQuery({
    queryKey: statsKeys.events(filter),
    queryFn: async ({ pageParam }) => (await statsSource()).events(filter, { offset: pageParam, limit: EVENTS_PAGE }),
    initialPageParam: 0,
    getNextPageParam: (last, pages) => {
      const loaded = pages.reduce((n, p) => n + p.rows.length, 0);
      return loaded < last.total ? loaded : undefined;
    },
    enabled,
  });

export const useExport = () =>
  useMutation({ mutationFn: async ({ format, range }: { format: ExportFormat; range: StatsRange }) => (await statsSource()).exportStats(format, range) });

export const useReveal = () => useMutation({ mutationFn: async (path: string) => (await statsSource()).revealExport(path) });

export function useClear() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: async () => (await statsSource()).clear(),
    onSuccess: () => qc.invalidateQueries({ queryKey: statsKeys.all }),
  });
}
