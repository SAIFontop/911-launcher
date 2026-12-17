import type { AppNotification } from "../models";
import { MOCK_FAVORITES, MOCK_SERVERS } from "../mock/servers";
import { MOCK_NOTIFICATIONS, MOCK_PROFILES, mockReadiness } from "../mock/misc";
import { runMockPreflight } from "../mock/preflight";
import type { DataSource } from "./source";

/** Small latency so loading skeletons are exercised like the real thing. */
const latency = <T,>(value: T, ms = 160): Promise<T> =>
  new Promise((resolve) => setTimeout(() => resolve(structuredClone(value)), ms));

let notifications: AppNotification[] = structuredClone(MOCK_NOTIFICATIONS);

export function createMockSource(opts: { speed?: number } = {}): DataSource {
  return {
    servers: {
      list: () => latency(MOCK_SERVERS),
      get: (key) => latency(MOCK_SERVERS.find((s) => s.server.key === key) ?? null, 60),
      favorites: () => latency(MOCK_FAVORITES),
      ping: (key) => latency(MOCK_SERVERS.find((s) => s.server.key === key)?.ping_ms ?? null, 60),
    },
    profiles: {
      list: () => latency(MOCK_PROFILES),
    },
    readiness: {
      check: (serverKey, profileId) => {
        const entry = MOCK_SERVERS.find((s) => s.server.key === serverKey);
        if (!entry) return latency([]);
        const profile = MOCK_PROFILES.find((p) => p.id === profileId);
        return latency(mockReadiness(entry, profile), 240);
      },
    },
    notifications: {
      list: () => latency(notifications, 80),
      markAllRead: async () => {
        notifications = notifications.map((n) => ({ ...n, read: true }));
      },
    },
    launcher: {
      play(req, onEvent) {
        const entry = MOCK_SERVERS.find((s) => s.server.key === req.server_key);
        const profile = MOCK_PROFILES.find((p) => p.id === req.profile_id);
        const readiness = entry ? mockReadiness(entry, profile) : [];
        const run = runMockPreflight(readiness, onEvent, { speed: opts.speed });
        return { cancel: run.cancel, simulateExit: run.exitGame };
      },
    },
  };
}
