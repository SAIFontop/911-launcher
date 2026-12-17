import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import type { ScanKind } from "./ipc.gen";
import { repairSource, type Progress } from "./source";

export const repairKeys = {
  all: ["repair"] as const,
  status: ["repair", "status"] as const,
  cache: ["repair", "cache"] as const,
  plan: (fixId: string) => ["repair", "plan", fixId] as const,
  mods: ["repair", "mods-health"] as const,
};

/** Refetch status when the backend finished a scan (start-up scan, preflight, another window). */
export function useScanUpdates() {
  const qc = useQueryClient();
  useEffect(() => repairSource.onScanned(() => void qc.invalidateQueries({ queryKey: repairKeys.status })), [qc]);
}

/** Latest progress event of the given operations; reset to `null` when `active` turns false. */
export function useProgress(ops: string[], active: boolean): Progress | null {
  const [p, setP] = useState<Progress | null>(null);
  const key = ops.join(",");
  useEffect(() => {
    if (!active) {
      setP(null);
      return;
    }
    const wanted = key.split(",");
    return repairSource.onProgress((x) => {
      if (wanted.includes(x.op)) setP(x);
    });
  }, [key, active]);
  return p;
}

export const useRepairStatus = () =>
  useQuery({
    queryKey: repairKeys.status,
    queryFn: () => repairSource.status(),
    refetchInterval: (q) => (q.state.data?.scanning ? 1000 : 15_000),
  });

export function useScan() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (kind: ScanKind) => repairSource.scan(kind),
    onSettled: () => {
      void qc.invalidateQueries({ queryKey: repairKeys.status });
      void qc.invalidateQueries({ queryKey: repairKeys.mods });
    },
  });
}

/** The plan of a fix; never cached, because its token is single use. */
export const usePlan = (fixId: string | null) =>
  useQuery({
    queryKey: repairKeys.plan(fixId ?? ""),
    queryFn: () => repairSource.plan(fixId!),
    enabled: !!fixId,
    staleTime: 0,
    gcTime: 0,
    retry: false,
    refetchOnWindowFocus: false,
  });

export function useApplyFix() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ fixId, token }: { fixId: string; token: string | null }) => repairSource.apply(fixId, token),
    onSettled: () => {
      void qc.invalidateQueries({ queryKey: repairKeys.cache });
      void qc.invalidateQueries({ queryKey: repairKeys.status });
    },
  });
}

export function useUndo() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (backupId: string) => repairSource.undo(backupId),
    onSettled: () => {
      void qc.invalidateQueries({ queryKey: repairKeys.cache });
      void qc.invalidateQueries({ queryKey: repairKeys.status });
    },
  });
}

export const useCacheInfo = (enabled: boolean) =>
  useQuery({ queryKey: repairKeys.cache, queryFn: () => repairSource.cacheInfo(), enabled, staleTime: 60_000, retry: false });

export const useModsHealth = () =>
  useQuery({ queryKey: repairKeys.mods, queryFn: () => repairSource.modsHealth(), staleTime: 30_000, retry: false });
