import { QueryClient, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { createMockSource } from "./mock-source";
import type { DataSource } from "./source";
import type { AppNotification } from "../models";
import { hasBackend } from "../ipc/backend";
import { createLauncherSource } from "./launcher-source";
import { createReadinessSource, watchReadiness } from "./readiness-source";
import { createNotificationsSource, type NotificationsSource } from "./notifications-source";
import { serversSource } from "../../features/servers/source";
import { profilesSource } from "../../features/mods/source";

export type { DataSource, LaunchHandle } from "./source";

/**
 * The single place that decides where data comes from.
 * Section parts live in that section's folder (e.g. `features/servers/source.ts`); the shared parts
 * (launcher, readiness, notifications) live next to this file. Inside the desktop app every part is
 * real; in the plain Vite preview and in unit tests (no backend) the mock keeps the screens usable.
 */
const mock = createMockSource();
const backend = hasBackend();
const servers = serversSource ?? mock.servers;
const notifications: NotificationsSource | null = backend ? createNotificationsSource() : null;

export const data: DataSource = {
  ...mock,
  servers,
  profiles: profilesSource ?? mock.profiles,
  launcher: backend ? createLauncherSource() : mock.launcher,
  readiness: backend ? createReadinessSource((key) => servers.get(key)) : mock.readiness,
  notifications: notifications ?? mock.notifications,
};

/** True when the data above is real (desktop app), false in the browser preview / tests. */
export const isRealData = backend;

/** New live notifications (desktop app only). Returns an unsubscribe function. */
export function onNotification(cb: (n: AppNotification) => void): () => void {
  return notifications?.onAdded(cb) ?? (() => {});
}

export const queryClient = new QueryClient({
  defaultOptions: {
    queries: { staleTime: 30_000, refetchOnWindowFocus: false, retry: 1 },
  },
});

export const keys = {
  servers: ["servers"] as const,
  server: (key: string) => ["servers", key] as const,
  favorites: ["favorites"] as const,
  profiles: ["profiles"] as const,
  readiness: (serverKey: string, profileId: string | null) => ["readiness", serverKey, profileId] as const,
  notifications: ["notifications"] as const,
  ping: (serverKey: string) => ["ping", serverKey] as const,
};

export const useServers = () => useQuery({ queryKey: keys.servers, queryFn: () => data.servers.list() });

export const useServer = (key: string | null) =>
  useQuery({
    queryKey: keys.server(key ?? ""),
    queryFn: () => data.servers.get(key!),
    enabled: !!key,
  });

/** Measured latency of one server, refreshed every 30 s (and live from `servers://connection` while connected). */
export const useServerPing = (key: string | null) =>
  useQuery({
    queryKey: keys.ping(key ?? ""),
    queryFn: () => data.servers.ping(key!),
    enabled: !!key,
    staleTime: 10_000,
    refetchInterval: 30_000,
  });

export const useFavorites = () => useQuery({ queryKey: keys.favorites, queryFn: () => data.servers.favorites() });

export const useProfiles = () => useQuery({ queryKey: keys.profiles, queryFn: () => data.profiles.list() });

export const useReadiness = (serverKey: string | null, profileId: string | null) =>
  useQuery({
    queryKey: keys.readiness(serverKey ?? "", profileId),
    queryFn: () => data.readiness.check(serverKey!, profileId),
    enabled: !!serverKey,
  });

notifications?.onAdded(() => void queryClient.invalidateQueries({ queryKey: keys.notifications }));
// READY panel: Mods and Cache change with mods, profiles, repair fixes and play (the cache grows).
if (backend) watchReadiness(() => void queryClient.invalidateQueries({ queryKey: ["readiness"] }));

export const useNotifications = () =>
  useQuery({ queryKey: keys.notifications, queryFn: () => data.notifications.list() });

export function useMarkNotificationsRead() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: () => data.notifications.markAllRead(),
    onSuccess: () => qc.invalidateQueries({ queryKey: keys.notifications }),
  });
}
