import { useFavorites, useServers } from "@/lib/data";
import type { ServerSummary } from "@/lib/models";
import { usePrefs } from "./store";

/** The server on Play (and behind every page header): the chosen one, else the first favorite. */
export function useSelectedServer(): { entry: ServerSummary | null; loading: boolean } {
  const key = usePrefs((s) => s.selectedServerKey);
  const servers = useServers();
  const favorites = useFavorites();
  const list = servers.data ?? [];
  const fallbackKey = favorites.data?.[0]?.server_key ?? list[0]?.server.key ?? null;
  const entry = list.find((s) => s.server.key === (key ?? fallbackKey)) ?? list.find((s) => s.server.key === fallbackKey) ?? null;
  return { entry, loading: servers.isLoading || favorites.isLoading };
}
