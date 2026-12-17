import { listen } from "@tauri-apps/api/event";
import { isTauri } from "@/app/window";
import {
  commands,
  type CrashRange,
  type CrashReport,
  type CrashStatus,
  type CrashSummary,
  type ExportResult,
  type Pattern,
} from "./ipc.gen";
import { createMockCrashSource } from "./mock";

/** Everything the crash screens read or trigger (SYSTEM.md 2.5 commands). */
export interface CrashSource {
  status(): Promise<CrashStatus>;
  list(range: CrashRange): Promise<CrashSummary[]>;
  get(id: string): Promise<CrashReport>;
  reanalyze(id: string): Promise<CrashReport>;
  patterns(): Promise<Pattern[]>;
  export(id: string, includeDump: boolean): Promise<ExportResult>;
  revealExport(path: string): Promise<void>;
  /** Called when the backend stored or updated a crash (`crash://updated`). Returns an unsubscribe. */
  subscribe(onChange: () => void): () => void;
}

/** Event the backend emits after it stored a crash (`UI_UPDATED_EVENT` in l911-crash). */
export const UPDATED_EVENT = "crash://updated";

function tauriSource(): CrashSource {
  return {
    status: () => commands.status(),
    list: (range) => commands.list(range),
    get: (id) => commands.get(id),
    reanalyze: (id) => commands.reanalyze(id),
    patterns: () => commands.patterns(),
    export: (id, includeDump) => commands.export(id, includeDump),
    revealExport: async (path) => {
      await commands.revealExport(path);
    },
    subscribe(onChange) {
      let stop: (() => void) | null = null;
      let cancelled = false;
      void listen(UPDATED_EVENT, () => onChange()).then((un) => {
        if (cancelled) un();
        else stop = un;
      });
      return () => {
        cancelled = true;
        stop?.();
      };
    },
  };
}

/** Real IPC inside Tauri; synthetic data in a plain browser (Vite dev, screenshots, tests). */
export const crashSource: CrashSource = isTauri() ? tauriSource() : createMockCrashSource();
