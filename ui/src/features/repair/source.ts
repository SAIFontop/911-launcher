import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { isTauri } from "@/app/window";
import { commands, type CacheInfo, type FixOutcome, type FixPlan, type RepairStatus, type ScanKind, type ScanReport } from "./ipc.gen";
import { createMockRepairSource } from "./mock";
import type { ModsHealth } from "./model";

/** `repair://progress` payload (`model::Progress` in l911-repair). */
export interface Progress {
  /** `scan`, `fix`, `cache_clean`, `reset`. */
  op: string;
  step: string;
  done: number;
  total: number;
}

/** Everything the repair screen reads or triggers (SYSTEM.md 2.4 commands). */
export interface RepairSource {
  status(): Promise<RepairStatus>;
  scan(kind: ScanKind): Promise<ScanReport>;
  /** Read-only: what a fix (or `all`) will change, with the confirmation token. */
  plan(fixId: string): Promise<FixPlan>;
  /** Applies a confirmed fix (`all` = "Repair all"). */
  apply(fixId: string, token: string | null): Promise<FixOutcome[]>;
  cacheInfo(): Promise<CacheInfo>;
  undo(backupId: string): Promise<FixOutcome>;
  openLink(linkId: string): Promise<void>;
  /** `plugin:l911-mods|health`; `null` while the mods section does not offer it. */
  modsHealth(): Promise<ModsHealth | null>;
  onProgress(cb: (p: Progress) => void): () => void;
  /** A scan finished (also the start-up quick scan the backend runs itself). */
  onScanned(cb: () => void): () => void;
}

export const PROGRESS_EVENT = "repair://progress";
export const SCANNED_EVENT = "repair://scanned";

function subscribe<T>(event: string, cb: (payload: T) => void): () => void {
  let stop: (() => void) | null = null;
  let cancelled = false;
  void listen<T>(event, (e) => cb(e.payload)).then((un) => {
    if (cancelled) un();
    else stop = un;
  });
  return () => {
    cancelled = true;
    stop?.();
  };
}

function tauriSource(): RepairSource {
  return {
    status: () => commands.status(),
    scan: (kind) => (kind === "full" ? commands.fullScan(null) : commands.quickScan()),
    plan: (fixId) => commands.planFix(fixId),
    apply: async (fixId, token) => (fixId === "all" ? commands.fixAll(token) : [await commands.fix(fixId, token)]),
    cacheInfo: () => commands.cacheInfo(true),
    undo: (backupId) => commands.undo(backupId),
    openLink: async (linkId) => {
      await commands.openLink(linkId);
    },
    modsHealth: async () => {
      try {
        return await invoke<ModsHealth>("plugin:l911-mods|health");
      } catch {
        return null;
      }
    },
    onProgress: (cb) => subscribe<Progress>(PROGRESS_EVENT, cb),
    onScanned: (cb) => subscribe<unknown>(SCANNED_EVENT, () => cb()),
  };
}

/** Real IPC inside Tauri; synthetic data in a plain browser (Vite dev, screenshots, tests). */
export const repairSource: RepairSource = isTauri() ? tauriSource() : createMockRepairSource();
