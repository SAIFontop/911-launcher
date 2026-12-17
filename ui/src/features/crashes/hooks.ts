import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import type { CrashRange } from "./ipc.gen";
import { crashSource } from "./source";

export const crashKeys = {
  all: ["crashes"] as const,
  status: ["crashes", "status"] as const,
  list: (range: CrashRange) => ["crashes", "list", range] as const,
  report: (id: string) => ["crashes", "report", id] as const,
  patterns: ["crashes", "patterns"] as const,
};

/** Refetch everything crash-related when the backend stores a crash. */
export function useCrashUpdates() {
  const qc = useQueryClient();
  useEffect(() => crashSource.subscribe(() => void qc.invalidateQueries({ queryKey: crashKeys.all })), [qc]);
}

export const useCrashStatus = () =>
  useQuery({
    queryKey: crashKeys.status,
    queryFn: () => crashSource.status(),
    // Until the start-up scan finishes the list keeps growing.
    refetchInterval: (q) => (q.state.data && q.state.data.initial_scan_done ? false : 3000),
  });

export const useCrashList = (range: CrashRange) =>
  useQuery({ queryKey: crashKeys.list(range), queryFn: () => crashSource.list(range) });

export const useCrashReport = (id: string | null) =>
  useQuery({ queryKey: crashKeys.report(id ?? ""), queryFn: () => crashSource.get(id!), enabled: !!id });

export const useCrashPatterns = () => useQuery({ queryKey: crashKeys.patterns, queryFn: () => crashSource.patterns() });

export function useReanalyze() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => crashSource.reanalyze(id),
    onSuccess: (report) => {
      qc.setQueryData(crashKeys.report(report.id), report);
      void qc.invalidateQueries({ queryKey: ["crashes", "list"] });
    },
  });
}

export const useExportCrash = () =>
  useMutation({ mutationFn: ({ id, includeDump }: { id: string; includeDump: boolean }) => crashSource.export(id, includeDump) });
