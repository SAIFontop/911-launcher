/**
 * TypeScript mirrors of the Rust models in docs/SYSTEM.md.
 * Field names stay snake_case to match serde's default output, so wave 2
 * can swap these for the specta-generated types without touching screens.
 */

/* ---------- SYSTEM.md 2.1 — servers ---------- */

export type Framework = "QBCore" | "Qbox" | "ESX" | "vRP" | "ND" | "Standalone" | "Unknown";

/** SYSTEM.md 2.1.3 endpoint_kind */
export type EndpointKind = "direct" | "relay" | "cdn_proxy" | "private";

export interface Endpoint {
  address: string;
  kind: EndpointKind;
  country: string | null;
  asn: string | null;
}

export interface Server {
  key: string;
  name_raw: string;
  name_plain: string;
  project_name: string | null;
  description: string | null;
  clients: number;
  max_clients: number;
  gametype: string;
  mapname: string;
  locale: string | null;
  country: string | null;
  tags: string[];
  resources: string[];
  server_version: string | null;
  enforce_build: number | null;
  pure_level: number | null;
  onesync: boolean | null;
  framework: Framework;
  anticheat: string[];
  banner_url: string | null;
  icon_version: number | null;
  discord: string | null;
  connect_endpoints: string[];
  endpoint: Endpoint | null;
  owner_name: string | null;
  upvote_power: number;
  /** ISO-8601 */
  last_seen: string;
}

/** favorites table (PLAN.md 4) */
export interface Favorite {
  server_key: string;
  profile_id: string | null;
  /** ISO-8601 */
  added_at: string;
}

/**
 * UI view of a server: the model plus what the screen needs around it.
 * `color` is the dominant colour of the banner (DESIGN.md §3 "server colours").
 */
export interface ServerSummary {
  server: Server;
  color: string;
  /** TCP-connect average, SYSTEM.md 2.1 "ping" */
  ping_ms: number | null;
}

/* ---------- SYSTEM.md 2.3 — profiles ---------- */

export type ProfileKind = "Play" | "Photo" | "Performance" | "Custom";

export interface Profile {
  id: string;
  name: string;
  kind: ProfileKind;
  mods: string[];
  settings_overrides: unknown[];
  visual_overrides: unknown[];
  /** Built-in profiles get a translated name (`profiles.builtin.<id>`). */
  builtin: boolean;
}

/* ---------- SYSTEM.md 1.5 — preflight ---------- */

export const PREFLIGHT_STEPS = [
  "game",
  "server",
  "build",
  "mods",
  "profile",
  "cache",
  "performance",
  "launch",
  "monitor",
] as const;

export type PreflightStepId = (typeof PREFLIGHT_STEPS)[number];

export type StepStatus = "pending" | "running" | "ok" | "warn" | "skipped" | "failed";

/** What the backend publishes on `preflight://step` and the game watcher events. */
export type PreflightEvent =
  | { type: "step"; step: PreflightStepId; status: StepStatus }
  /** `reason` is an i18n key (`errors.<code>`) or a short technical text. */
  | { type: "failed"; step: PreflightStepId; reason: string }
  /** FiveM already runs: the user must confirm joining from it (`LaunchHandle.confirm`) or cancel. */
  | { type: "confirm"; reason: "game_running" }
  | { type: "game-started" }
  | { type: "game-exited" };

export interface PreflightRequest {
  server_key: string;
  profile_id: string | null;
}

/* ---------- Play screen readiness (PLAN.md 3.0) ---------- */

export type ReadinessId = "build" | "mods" | "cache" | "vram" | "crashes";
/** `unknown` = the owning section cannot answer (yet): shown dimmed, never counted as a note. */
export type ReadinessStatus = "ok" | "warn" | "danger" | "unknown";

export interface ReadinessItem {
  id: ReadinessId;
  status: ReadinessStatus;
  /** Interpolation values for the `ready.<id>.<status>` strings. */
  params: Record<string, string | number>;
  /** Why an `unknown` item has no value: an i18n key under `ready.unavailable.`. */
  reason?: "noSource" | "noFiveM" | "error" | "notEnforced";
}

/* ---------- Notifications (l911-core Notify event) ---------- */

export type NotificationKind = "server_change" | "fivem_update" | "crash" | "slot_free" | "system";

export interface AppNotification {
  id: string;
  kind: NotificationKind;
  /** i18n key under `notify.` */
  key: string;
  params: Record<string, string | number>;
  /** ISO-8601 */
  at: string;
  read: boolean;
  /** Level of the core `Notify` event (tints the icon). */
  level?: "info" | "success" | "warning" | "error";
  /** Server the notification is about (click → select it on Play). */
  server_key?: string;
  /** Crash report to open. */
  crash_id?: string;
}
