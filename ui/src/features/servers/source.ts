import type { DataSource } from "../../lib/data/source";
import type { ServerSummary } from "../../lib/models";
import { usePrefs } from "../../app/store";
import { commands, hasBackend, onServerEvent, SERVER_EVENTS, type ConnectionInfo } from "./api";
import { toFavorite, viewToSummary } from "./adapt";

/** Servers the user opened or joined recently, newest first (shown on Play next to favorites). */
const RECENT_KEY = "l911.servers.recent";
const RECENT_MAX = 12;
/** Play needs something to show before the first favorite: the busiest servers fill up to this. */
const PLAY_MIN = 8;

export function recentKeys(): string[] {
  try {
    const v = JSON.parse(localStorage.getItem(RECENT_KEY) ?? "[]");
    return Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : [];
  } catch {
    return [];
  }
}

export function rememberServer(key: string): void {
  const next = [key, ...recentKeys().filter((k) => k !== key)].slice(0, RECENT_MAX);
  try {
    localStorage.setItem(RECENT_KEY, JSON.stringify(next));
  } catch {
    /* storage full or disabled: recent list is a convenience only */
  }
}

const unique = (keys: (string | null | undefined)[]) => [...new Set(keys.filter((k): k is string => !!k))];

/**
 * Real `servers` part of the DataSource (Play screen, favorites, palette).
 * `list()` is deliberately small: favorites, the selected server, recent ones, then the busiest
 * servers to fill Play. The full 30k list lives in the Servers page (`commands.list`).
 */
function createServersSource(): DataSource["servers"] {
  return {
    async list(): Promise<ServerSummary[]> {
      const favorites = await commands.favorites();
      const wanted = unique([...favorites.map((f) => f.server_key), usePrefs.getState().selectedServerKey, ...recentKeys()]);
      if (wanted.length < PLAY_MIN) {
        const top = await commands.list("", { hide_empty: true }, "players", { offset: 0, limit: PLAY_MIN });
        for (const r of top.rows) if (wanted.length < PLAY_MIN && !wanted.includes(r.key)) wanted.push(r.key);
      }
      const views = wanted.length ? await commands.summaries(wanted) : [];
      return views.map(viewToSummary);
    },
    async get(key: string) {
      try {
        return viewToSummary(await commands.get(key));
      } catch {
        // Offline or API paused: what the index/DB knows is still better than nothing.
        const [v] = await commands.summaries([key]);
        return v ? viewToSummary(v) : null;
      }
    },
    async favorites() {
      return (await commands.favorites()).map(toFavorite);
    },
    async ping(key: string) {
      try {
        return (await commands.latency(key)) ?? null;
      } catch {
        return null;
      }
    },
  };
}

/** Keeps Play's queries fresh when the list or favorites change in the backend. */
function watchBackend() {
  const refresh = (what: "servers" | "favorites" | "both") => {
    void import("../../lib/data").then(({ queryClient, keys }) => {
      if (what !== "favorites") void queryClient.invalidateQueries({ queryKey: keys.servers });
      if (what !== "servers") void queryClient.invalidateQueries({ queryKey: keys.favorites });
    });
  };
  void onServerEvent(SERVER_EVENTS.updated, () => refresh("servers"));
  void onServerEvent(SERVER_EVENTS.favorites, () => refresh("both"));
  // While connected, the backend pings the server every 10 s: Play shows that value at once.
  void onServerEvent<ConnectionInfo | null>(SERVER_EVENTS.connection, (c) => {
    if (!c?.server_key || c.ping_ms == null) return;
    const key = c.server_key;
    const ms = c.ping_ms;
    void import("../../lib/data").then(({ queryClient, keys }) => queryClient.setQueryData(keys.ping(key), ms));
  });
  // The selected server must be part of `list()` for Play to show it.
  usePrefs.subscribe((s, prev) => {
    if (s.selectedServerKey && s.selectedServerKey !== prev.selectedServerKey) {
      rememberServer(s.selectedServerKey);
      refresh("servers");
    }
  });
}

/**
 * Real data for servers (owned by the servers session). `null` outside the desktop app
 * (plain Vite preview, unit tests), where the mock keeps the screens usable.
 */
export const serversSource: DataSource["servers"] | null = hasBackend() ? createServersSource() : null;

if (serversSource) watchBackend();
