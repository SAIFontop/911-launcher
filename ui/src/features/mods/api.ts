import { listen } from "@tauri-apps/api/event";
import { isTauri } from "@/app/window";
import {
  commands,
  type ActiveSet,
  type CompatReport,
  type Conflict,
  type GraphicsChange,
  type GraphicsDoc,
  type GraphicsSchema,
  type InstallOptions,
  type ModFileRow,
  type ModInfo,
  type ModsSettings,
  type ModsStatus,
  type Plan,
  type Profile,
  type Progress,
  type StagingInfo,
  type WeaponChange,
  type WeaponContext,
  type WeaponPreview,
  type WeaponsView,
} from "./ipc.gen";
import { createMockMods } from "./mock";

/** Events emitted by `l911-mods` (crates/l911-mods/src/service.rs). */
export const EV = {
  progress: "mods://progress",
  changed: "mods://changed",
  activeSet: "mods://active-set",
} as const;

type Unlisten = () => void;

export type DropEvent = { type: "over" } | { type: "leave" } | { type: "drop"; paths: string[] };

/** Everything the Mods page needs. Real = Tauri IPC; browser = mock. */
export interface ModsApi {
  status(): Promise<ModsStatus>;
  list(): Promise<ModInfo[]>;
  files(modId: string): Promise<ModFileRow[]>;
  active(): Promise<ActiveSet>;
  import(path: string): Promise<StagingInfo>;
  plan(stagingId: string, opts: InstallOptions): Promise<Plan>;
  install(stagingId: string, opts: InstallOptions): Promise<ModInfo>;
  discard(stagingId: string): Promise<void>;
  uninstall(modId: string): Promise<void>;
  toggle(modId: string, on: boolean): Promise<ModInfo>;
  setLoadOrder(ids: string[]): Promise<ModInfo[]>;
  conflicts(): Promise<Conflict[]>;
  conflictPick(target: string, modId: string | null): Promise<Conflict[]>;
  compat(pureLevel: number, serverKey: string | null): Promise<CompatReport>;
  profiles(): Promise<Profile[]>;
  profileSave(p: Profile): Promise<Profile>;
  profileDelete(id: string): Promise<void>;
  profileActivate(id: string): Promise<Profile>;
  profileBind(serverKey: string, profileId: string | null): Promise<void>;
  weapons(): Promise<WeaponsView>;
  weaponApply(ctx: WeaponContext, changes: WeaponChange[]): Promise<void>;
  weaponPreview(weapon: string): Promise<WeaponPreview>;
  graphicsSchema(): Promise<GraphicsSchema>;
  graphicsDoc(file: string): Promise<GraphicsDoc>;
  graphicsApply(changes: GraphicsChange[]): Promise<void>;
  presetApply(id: string, on: boolean): Promise<void>;
  settings(): Promise<ModsSettings>;
  saveSettings(s: ModsSettings): Promise<ModsSettings>;
  onProgress(cb: (p: Progress) => void): Promise<Unlisten>;
  onChanged(cb: () => void): Promise<Unlisten>;
  /** Files dragged over the window (real paths in the app; names only in the browser). */
  onDrop(cb: (e: DropEvent) => void): Promise<Unlisten>;
}

const on = <T>(name: string, cb: (p: T) => void): Promise<Unlisten> => listen<T>(name, (e) => cb(e.payload));

function createTauriMods(): ModsApi {
  return {
    status: () => commands.status(),
    list: () => commands.list(),
    files: (id) => commands.files(id),
    active: () => commands.active(),
    import: (path) => commands.import(path),
    plan: (id, opts) => commands.plan(id, opts),
    install: (id, opts) => commands.install(id, opts),
    discard: (id) => commands.discard(id),
    uninstall: async (id) => {
      await commands.uninstall(id);
    },
    toggle: (id, v) => commands.toggle(id, v),
    setLoadOrder: (ids) => commands.setLoadOrder(ids),
    conflicts: () => commands.conflicts(),
    conflictPick: (t, m) => commands.conflictPick(t, m),
    compat: (l, k) => commands.compat(l, k),
    profiles: () => commands.profiles(),
    profileSave: (p) => commands.profileSave(p),
    profileDelete: async (id) => {
      await commands.profileDelete(id);
    },
    profileActivate: (id) => commands.profileActivate(id),
    profileBind: async (k, p) => {
      await commands.profileBind(k, p);
    },
    weapons: () => commands.weapons(),
    weaponApply: async (c, ch) => {
      await commands.weaponApply(c, ch);
    },
    weaponPreview: (w) => commands.weaponPreview(w),
    graphicsSchema: () => commands.graphicsSchema(),
    graphicsDoc: (f) => commands.graphicsDoc(f),
    graphicsApply: async (c) => {
      await commands.graphicsApply(c);
    },
    presetApply: async (id, v) => {
      await commands.presetApply(id, v);
    },
    settings: () => commands.settingsGet(),
    saveSettings: (s) => commands.settingsSet(s),
    onProgress: (cb) => on(EV.progress, cb),
    onChanged: (cb) => on(EV.changed, () => cb()),
    onDrop: async (cb) => {
      const { getCurrentWebview } = await import("@tauri-apps/api/webview");
      return getCurrentWebview().onDragDropEvent((e) => {
        const p = e.payload;
        if (p.type === "drop") cb({ type: "drop", paths: p.paths });
        else if (p.type === "leave") cb({ type: "leave" });
        else cb({ type: "over" });
      });
    },
  };
}

let api: ModsApi | null = null;
export function modsApi(): ModsApi {
  api ??= isTauri() ? createTauriMods() : createMockMods();
  return api;
}

/** The error shape commands reject with (`ErrorPayload`), or anything else. */
export function errorCode(e: unknown): { code: string; detail: string | null } {
  if (e && typeof e === "object" && "code" in e) {
    const o = e as { code: string; detail?: string | null };
    return { code: o.code, detail: o.detail ?? null };
  }
  return { code: "unknown", detail: e instanceof Error ? e.message : typeof e === "string" ? e : null };
}
