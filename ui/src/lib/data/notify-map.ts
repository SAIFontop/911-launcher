import type { CoreEvent } from "../ipc/core.gen";
import type { AppNotification } from "../models";

/** Order of importance when one `server_change` carries several fields. */
const CHANGE_PRIORITY = ["pure_level", "enforce_build", "endpoint", "server_version", "resources"] as const;
export type ChangeField = (typeof CHANGE_PRIORITY)[number];
export const CHANGE_FIELDS: readonly ChangeField[] = CHANGE_PRIORITY;

/** Core `Notify` titles that have their own text (`notify.core.<title>`). */
export const CORE_TITLES = ["journal_recovered", "journal_recovery_incomplete", "session_revert_incomplete"] as const;

interface ServerChangeMsg {
  key: string;
  name?: string;
  changes: { field: string; old?: string | null; new?: string | null }[];
}
interface SlotFreeMsg {
  key: string;
  state: string;
}

function parse<T>(s: string): T | null {
  try {
    return JSON.parse(s) as T;
  } catch {
    return null;
  }
}

type Draft = Omit<AppNotification, "id" | "read">;

/**
 * Core event → notification (without id). `null` for events that are not notifications.
 * `CrashDetected` is only published for crashes caught live (not the initial 90-day scan),
 * so every one of them is news.
 */
export function notificationFromEvent(ev: CoreEvent, now = Date.now()): Draft | null {
  const at = new Date(now).toISOString();
  switch (ev.type) {
    case "FiveMUpdated":
      return { kind: "fivem_update", key: "fivemUpdated", params: { build: ev.data.new_version }, at, level: "info" };
    case "CrashDetected":
      return {
        kind: "crash",
        key: "crashDetectedPlain",
        params: { summary: ev.data.summary },
        at: new Date(ev.data.at || now).toISOString(),
        level: "error",
        crash_id: ev.data.crash_id,
      };
    case "Notify": {
      const { title, message, level } = ev.data;
      if (title === "server_change") {
        const m = parse<ServerChangeMsg>(message);
        if (!m?.key || !Array.isArray(m.changes) || m.changes.length === 0) return null;
        const server = m.name || m.key;
        const fields = new Set(m.changes.map((c) => c.field));
        const top = CHANGE_PRIORITY.find((f) => fields.has(f));
        const change = m.changes.find((c) => c.field === top);
        if (m.changes.length > 1 || !top || !change) {
          return { kind: "server_change", key: "change.multiple", params: { server }, at, level, server_key: m.key };
        }
        if (top === "pure_level") {
          return { kind: "server_change", key: "pureLevelChanged", params: { server, level: change.new ?? "—" }, at, level, server_key: m.key };
        }
        return { kind: "server_change", key: `change.${top}`, params: { server, value: change.new ?? "—" }, at, level, server_key: m.key };
      }
      if (title === "slot_free") {
        const m = parse<SlotFreeMsg>(message);
        if (!m?.key) return null;
        const state = m.state === "joined" ? "joined" : "failed";
        return { kind: "slot_free", key: `queue.${state}`, params: { server: m.key }, at, level, server_key: m.key };
      }
      const known = (CORE_TITLES as readonly string[]).includes(title);
      return {
        kind: "system",
        key: known ? `core.${title}` : "core.generic",
        params: { message, title },
        at,
        level,
      };
    }
    default:
      return null;
  }
}
