import { listen } from "@tauri-apps/api/event";
import { L911_EVENT, type CoreEvent } from "../ipc/core.gen";
import type { AppNotification } from "../models";
import { commands as servers } from "../../features/servers/ipc.gen";
import { commands as crash } from "../../features/crashes/ipc.gen";
import type { DataSource } from "./source";
import { notificationFromEvent } from "./notify-map";

const STORE_KEY = "l911.notifications";
const MAX = 60;

function load(): AppNotification[] {
  try {
    const v = JSON.parse(localStorage.getItem(STORE_KEY) ?? "[]");
    return Array.isArray(v) ? (v as AppNotification[]) : [];
  } catch {
    return [];
  }
}

function save(list: AppNotification[]) {
  try {
    localStorage.setItem(STORE_KEY, JSON.stringify(list.slice(0, MAX)));
  } catch {
    /* storage full or disabled: notifications stay in memory */
  }
}

/** Best effort: the server's display name for a key (`slot_free` only carries the key). */
async function serverName(key: string): Promise<string | null> {
  try {
    const [v] = await servers.summaries([key]);
    return v ? v.server.project_name || v.server.name_plain : null;
  } catch {
    return null;
  }
}

/** Best effort: the server a live crash happened on. */
async function crashServer(id: string): Promise<string | null> {
  try {
    const r = await crash.get(id);
    return r.context.server_name ?? null;
  } catch {
    return null;
  }
}

export type NotificationsSource = DataSource["notifications"] & {
  /** Called for every new notification (after enrichment); the shell refreshes and may toast. */
  onAdded(cb: (n: AppNotification) => void): () => void;
};

/**
 * Real notifications: core `Notify` (servers' `server_change`/`slot_free`, journal recovery),
 * `FiveMUpdated` and live `CrashDetected`, from `l911://event`. Kept in localStorage (last 60).
 */
export function createNotificationsSource(): NotificationsSource {
  let list = load();
  let seq = 0;
  const subs = new Set<(n: AppNotification) => void>();

  const add = async (ev: CoreEvent) => {
    const draft = notificationFromEvent(ev);
    if (!draft) return;
    if (draft.kind === "slot_free" && draft.server_key) {
      draft.params.server = (await serverName(draft.server_key)) ?? draft.server_key;
    }
    if (draft.kind === "crash" && draft.crash_id) {
      const server = await crashServer(draft.crash_id);
      if (server) {
        draft.key = "crashDetected";
        draft.params = { server };
      }
    }
    const n: AppNotification = { ...draft, id: `${Date.now().toString(36)}-${(seq++).toString(36)}`, read: false };
    list = [n, ...list].slice(0, MAX);
    save(list);
    for (const cb of subs) cb(n);
  };

  void listen<CoreEvent>(L911_EVENT, ({ payload }) => void add(payload)).catch(() => {});

  return {
    list: async () => structuredClone(list),
    markAllRead: async () => {
      list = list.map((n) => ({ ...n, read: true }));
      save(list);
    },
    onAdded(cb) {
      subs.add(cb);
      return () => subs.delete(cb);
    },
  };
}
