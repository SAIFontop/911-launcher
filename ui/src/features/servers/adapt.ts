/**
 * Pure helpers between the generated IPC types (ipc.gen.ts) and the app models (lib/models.ts).
 * No IPC here, so everything is unit-tested.
 */
import type { Favorite, Framework as AppFramework, Server as AppServer, ServerSummary } from "@/lib/models";
import type { EndpointKind, FavoriteView, Framework, ListFilters, Server, ServerRow, ServerView, SortKey } from "./ipc.gen";

/**
 * `models.ts` has no "Unknown" framework yet (requested in docs/requests/servers.md);
 * the value passes through unchanged and screens that print it translate it.
 */
const fw = (f: Framework) => f as AppFramework;

export function toAppServer(s: Server): AppServer {
  return {
    key: s.key,
    name_raw: s.name_raw,
    name_plain: s.name_plain,
    project_name: s.project_name ?? null,
    description: s.description ?? null,
    clients: s.clients,
    max_clients: s.max_clients,
    gametype: s.gametype,
    mapname: s.mapname,
    locale: s.locale ?? null,
    country: s.country ?? null,
    tags: s.tags,
    resources: s.resources,
    server_version: s.server_version ?? null,
    enforce_build: s.enforce_build ?? null,
    pure_level: s.pure_level ?? null,
    onesync: s.onesync ?? null,
    framework: fw(s.framework),
    anticheat: s.anticheat,
    banner_url: s.banner_url ?? null,
    icon_version: s.icon_version ?? null,
    discord: s.discord ?? null,
    connect_endpoints: s.connect_endpoints,
    endpoint: s.endpoint
      ? { address: s.endpoint.address, kind: s.endpoint.kind, country: s.endpoint.country ?? null, asn: s.endpoint.asn ?? null }
      : null,
    owner_name: s.owner_name ?? null,
    upvote_power: s.upvote_power,
    last_seen: s.last_seen,
  };
}

export function viewToSummary(v: ServerView): ServerSummary {
  return { server: toAppServer(v.server), color: v.color, ping_ms: v.ping_ms ?? null };
}

/** A list row as a card entry. Fields the row does not carry stay empty until details load. */
export function rowToSummary(r: ServerRow): ServerSummary {
  return {
    server: {
      key: r.key,
      name_raw: r.name_plain,
      name_plain: r.name_plain,
      project_name: r.project_name ?? null,
      description: r.description ?? null,
      clients: r.clients,
      max_clients: r.max_clients,
      gametype: "",
      mapname: "",
      locale: r.locale ?? null,
      country: r.country ?? null,
      tags: r.tags,
      resources: [],
      server_version: null,
      enforce_build: r.enforce_build ?? null,
      pure_level: null,
      onesync: null,
      framework: fw(r.framework),
      anticheat: [],
      banner_url: r.banner_url ?? null,
      icon_version: null,
      discord: null,
      connect_endpoints: [],
      endpoint: null,
      owner_name: null,
      upvote_power: r.upvote_power,
      last_seen: "",
    },
    color: r.color,
    ping_ms: r.ping_ms ?? null,
  };
}

export function toFavorite(f: FavoriteView): Favorite {
  return { server_key: f.server_key, profile_id: f.profile_id ?? null, added_at: f.added_at };
}

/* ---------------- filters ---------------- */

/** Every filter the page offers, with the defaults that mean "no filter". */
export interface FilterState {
  query: string;
  sort: SortKey;
  country: string;
  language: string;
  framework: Framework | "all";
  kind: EndpointKind | "all";
  tags: string[];
  minPlayers: number;
  hideFull: boolean;
  hideEmpty: boolean;
  hideAllowlisted: boolean;
  favoritesOnly: boolean;
}

export const ALL = "all";

export const DEFAULT_FILTERS: FilterState = {
  query: "",
  sort: "relevance",
  country: ALL,
  language: ALL,
  framework: ALL,
  kind: ALL,
  tags: [],
  minPlayers: 0,
  hideFull: false,
  hideEmpty: true,
  hideAllowlisted: false,
  favoritesOnly: false,
};

export function toListFilters(f: FilterState): ListFilters {
  return {
    countries: f.country === ALL ? [] : [f.country],
    languages: f.language === ALL ? [] : [f.language],
    frameworks: f.framework === ALL ? [] : [f.framework],
    tags: f.tags,
    endpoint_kinds: f.kind === ALL ? [] : [f.kind],
    min_players: f.minPlayers,
    hide_full: f.hideFull,
    hide_empty: f.hideEmpty,
    hide_allowlisted: f.hideAllowlisted,
    favorites_only: f.favoritesOnly,
    build: null,
  };
}

/** Filters that differ from the defaults (search text and sort aside). */
export function activeFilterCount(f: FilterState): number {
  const d = DEFAULT_FILTERS;
  return (
    Number(f.country !== d.country) +
    Number(f.language !== d.language) +
    Number(f.framework !== d.framework) +
    Number(f.kind !== d.kind) +
    f.tags.length +
    Number(f.minPlayers !== d.minPlayers) +
    Number(f.hideFull !== d.hideFull) +
    Number(f.hideEmpty !== d.hideEmpty) +
    Number(f.hideAllowlisted !== d.hideAllowlisted) +
    Number(f.favoritesOnly !== d.favoritesOnly)
  );
}

export function toggleTag(tags: string[], tag: string): string[] {
  const t = tag.toLowerCase();
  return tags.includes(t) ? tags.filter((x) => x !== t) : [...tags, t];
}

/* ---------------- history ---------------- */

/** Peak-hours grid slot (0 = Monday 00:00 local, 167 = Sunday 23:00). */
export function slotDayHour(slot: number): { day: number; hour: number } {
  return { day: Math.floor(slot / 24), hour: slot % 24 };
}

/** 0–1 intensity per slot, relative to the busiest one; null = no samples. */
export function peakIntensity(peak: (number | null)[]): (number | null)[] {
  const max = Math.max(0, ...peak.filter((v): v is number => v != null));
  return peak.map((v) => (v == null ? null : max > 0 ? v / max : 0));
}

/** uPlot data from samples: seconds on x, players on y. */
export function samplesToSeries(samples: { at: number; clients: number }[]): [number[], number[]] {
  const sorted = [...samples].sort((a, b) => a.at - b.at);
  return [sorted.map((s) => s.at / 1000), sorted.map((s) => s.clients)];
}

/* ---------------- errors ---------------- */

const KNOWN_ERRORS = new Set(["network", "timeout", "http", "not_found", "api_paused", "invalid_response", "unknown_server", "busy", "db", "players_hidden"]);

/** `servers.timeout` → `srv.error.timeout`; anything else → the generic line. */
export function errorKey(e: unknown): string {
  const code = typeof e === "object" && e && "code" in e ? String((e as { code: unknown }).code) : "";
  const short = code.startsWith("servers.") ? code.slice("servers.".length) : "";
  return KNOWN_ERRORS.has(short) ? `srv.error.${short}` : "srv.error.generic";
}

/** The `connect` address a user can paste into F8: never more than what the API announced. */
export function connectCommand(target: string): string {
  return `connect ${target}`;
}
