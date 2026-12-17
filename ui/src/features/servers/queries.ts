import { keepPreviousData, useInfiniteQuery, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { keys as appKeys } from "@/lib/data";
import { commands, hasBackend, onServerEvent, SERVER_EVENTS, type HistoryRange, type QueueStatus } from "./api";
import { toListFilters, type FilterState } from "./adapt";

/** Page size of the grid / list (the backend clamps to 500). */
export const PAGE = 48;

export const srvKeys = {
  all: ["srv"] as const,
  list: (f: FilterState) => ["srv", "list", f] as const,
  facets: ["srv", "facets"] as const,
  status: ["srv", "status"] as const,
  detail: (key: string) => ["srv", "detail", key] as const,
  players: (key: string) => ["srv", "players", key] as const,
  resources: (key: string) => ["srv", "resources", key] as const,
  history: (key: string, range: HistoryRange) => ["srv", "history", key, range] as const,
  changes: (key: string) => ["srv", "changes", key] as const,
  queue: ["srv", "queue"] as const,
};

const enabled = hasBackend();

export function useServerList(filters: FilterState) {
  return useInfiniteQuery({
    queryKey: srvKeys.list(filters),
    enabled,
    initialPageParam: 0,
    queryFn: ({ pageParam }) => commands.list(filters.query, toListFilters(filters), filters.sort, { offset: pageParam, limit: PAGE }),
    getNextPageParam: (last, pages) => {
      const loaded = pages.reduce((n, p) => n + p.rows.length, 0);
      return loaded < last.total ? loaded : undefined;
    },
    placeholderData: keepPreviousData,
    staleTime: 15_000,
  });
}

export const useFacets = () => useQuery({ queryKey: srvKeys.facets, queryFn: () => commands.facets(), enabled, staleTime: 60_000 });

export const useServersStatus = () =>
  useQuery({ queryKey: srvKeys.status, queryFn: () => commands.status(), enabled, refetchInterval: (q) => (q.state.data?.count ? 30_000 : 2_000) });

export const useServerDetail = (key: string | null) =>
  useQuery({ queryKey: srvKeys.detail(key ?? ""), queryFn: () => commands.get(key!), enabled: enabled && !!key, staleTime: 60_000 });

export const usePlayers = (key: string | null, on: boolean) =>
  useQuery({ queryKey: srvKeys.players(key ?? ""), queryFn: () => commands.players(key!), enabled: enabled && !!key && on, staleTime: 30_000, retry: false });

export const useResources = (key: string | null, on: boolean) =>
  useQuery({ queryKey: srvKeys.resources(key ?? ""), queryFn: () => commands.resources(key!), enabled: enabled && !!key && on, staleTime: 60_000, retry: false });

export const useHistory = (key: string | null, range: HistoryRange, on: boolean) =>
  useQuery({ queryKey: srvKeys.history(key ?? "", range), queryFn: () => commands.history(key!, range), enabled: enabled && !!key && on });

export const useChanges = (key: string | null, on: boolean) =>
  useQuery({ queryKey: srvKeys.changes(key ?? ""), queryFn: () => commands.changes(key!), enabled: enabled && !!key && on });

/** Favorite on/off; refreshes the page, the drawer and Play. */
export function useToggleFavorite() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ key, on }: { key: string; on: boolean }) => (on ? commands.favoriteAdd(key) : commands.favoriteRemove(key)),
    onSuccess: (_d, { key }) => {
      void qc.invalidateQueries({ queryKey: srvKeys.detail(key) });
      void qc.invalidateQueries({ queryKey: ["srv", "list"] });
      void qc.invalidateQueries({ queryKey: appKeys.favorites });
      void qc.invalidateQueries({ queryKey: appKeys.servers });
    },
  });
}

/** Current auto-queue run, kept live by `servers://queue`. */
export function useQueue() {
  const qc = useQueryClient();
  const q = useQuery({ queryKey: srvKeys.queue, queryFn: () => commands.queueStatus(), enabled });
  useEffect(() => {
    if (!enabled) return;
    const un = onServerEvent<QueueStatus>(SERVER_EVENTS.queue, (st) => qc.setQueryData(srvKeys.queue, st));
    return () => void un.then((f) => f());
  }, [qc]);
  const start = useMutation({ mutationFn: (key: string) => commands.queueStart(key), onSuccess: (st) => qc.setQueryData(srvKeys.queue, st) });
  const cancel = useMutation({ mutationFn: () => commands.queueCancel(), onSuccess: (st) => qc.setQueryData(srvKeys.queue, st) });
  return { status: q.data ?? null, start, cancel };
}

/** Re-queries the list when the backend swaps in a new one (cache → network, 10-min refresh). */
export function useListUpdates() {
  const qc = useQueryClient();
  const [at, setAt] = useState(0);
  useEffect(() => {
    if (!enabled) return;
    const un = onServerEvent(SERVER_EVENTS.updated, () => {
      setAt(Date.now());
      void qc.invalidateQueries({ queryKey: srvKeys.all });
    });
    return () => void un.then((f) => f());
  }, [qc]);
  return at;
}

export function useRefreshAll() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: () => commands.refreshAll(),
    onSettled: () => void qc.invalidateQueries({ queryKey: srvKeys.all }),
  });
}

/** Text input → query with a short debounce (search runs on every keystroke otherwise). */
export function useDebounced<T>(value: T, ms = 120): T {
  const [v, setV] = useState(value);
  useEffect(() => {
    const id = setTimeout(() => setV(value), ms);
    return () => clearTimeout(id);
  }, [value, ms]);
  return v;
}
