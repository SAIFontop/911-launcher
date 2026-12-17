import { create } from "zustand";
import type { VisualKind } from "./ipc.gen";

/** An open editor tab: a file on disk, an RPF archive (browser), or a text entry inside one. */
export type Tab =
  | { id: string; type: "file"; path: string }
  | { id: string; type: "rpf"; path: string }
  | { id: string; type: "entry"; path: string; entry: string };

export const fileTab = (path: string): Tab => ({ id: `file:${path.toLowerCase()}`, type: "file", path });
export const rpfTab = (path: string): Tab => ({ id: `rpf:${path.toLowerCase()}`, type: "rpf", path });
export const entryTab = (path: string, entry: string): Tab => ({ id: `entry:${path.toLowerCase()}::${entry.toLowerCase()}`, type: "entry", path, entry });

interface FilesUi {
  tabs: Tab[];
  active: string | null;
  /** Unsaved buffers, by tab id. */
  dirty: Record<string, boolean>;
  /** Diff of the active file against a backup. */
  diff: { backupId: string; path: string } | null;
  visual: VisualKind | null;
  side: "backups" | "activity";
  /** One-shot "go to line" requests from the problems list. */
  reveal: { id: string; line: number; column: number; n: number } | null;
  /** Tree nodes the user expanded (paths, lower-case). */
  expanded: Record<string, boolean>;
  selected: string | null;
  open(tab: Tab): void;
  close(id: string): void;
  activate(id: string): void;
  setDirty(id: string, dirty: boolean): void;
  showDiff(d: { backupId: string; path: string } | null): void;
  openVisual(k: VisualKind | null): void;
  setSide(s: "backups" | "activity"): void;
  revealAt(id: string, line: number, column: number): void;
  toggle(path: string, open?: boolean): void;
  select(path: string | null): void;
}

let revealSeq = 0;

export const useFilesUi = create<FilesUi>()((set) => ({
  tabs: [],
  active: null,
  dirty: {},
  diff: null,
  visual: null,
  side: "backups",
  reveal: null,
  expanded: {},
  selected: null,
  open: (tab) =>
    set((s) => ({
      tabs: s.tabs.some((t) => t.id === tab.id) ? s.tabs : [...s.tabs, tab],
      active: tab.id,
      diff: null,
    })),
  close: (id) =>
    set((s) => {
      const i = s.tabs.findIndex((t) => t.id === id);
      const tabs = s.tabs.filter((t) => t.id !== id);
      const active = s.active === id ? (tabs[Math.min(i, tabs.length - 1)]?.id ?? null) : s.active;
      const dirty = { ...s.dirty };
      delete dirty[id];
      return { tabs, active, dirty, diff: s.active === id ? null : s.diff };
    }),
  activate: (id) => set({ active: id, diff: null }),
  setDirty: (id, d) => set((s) => (!!s.dirty[id] === d ? s : { dirty: { ...s.dirty, [id]: d } })),
  showDiff: (diff) => set({ diff }),
  openVisual: (visual) => set({ visual }),
  setSide: (side) => set({ side }),
  revealAt: (id, line, column) => set({ reveal: { id, line, column, n: ++revealSeq } }),
  toggle: (path, open) =>
    set((s) => {
      const k = path.toLowerCase();
      return { expanded: { ...s.expanded, [k]: open ?? !s.expanded[k] } };
    }),
  select: (selected) => set({ selected }),
}));
