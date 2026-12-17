import type { AppNotification, Profile, ReadinessItem, ServerSummary } from "../models";

export const MOCK_PROFILES: Profile[] = [
  { id: "performance", name: "Performance", kind: "Performance", mods: [], settings_overrides: [], visual_overrides: [], builtin: true },
  { id: "balanced", name: "Balanced", kind: "Play", mods: ["m-handling"], settings_overrides: [], visual_overrides: [], builtin: true },
  { id: "cinematic", name: "Cinematic", kind: "Photo", mods: ["m-visuals", "m-handling"], settings_overrides: [], visual_overrides: [], builtin: true },
  { id: "night-patrol", name: "Night Patrol", kind: "Custom", mods: ["m-visuals", "m-sirens"], settings_overrides: [], visual_overrides: [], builtin: false },
];

/** Mock VRAM budget of the user's RTX 4060 Laptop. */
const VRAM_TOTAL_GB = 8;

/**
 * The checks the READY panel shows (PLAN.md 3.0): build, mods vs pureLevel,
 * cache size, VRAM, repeated crashes.
 */
export function mockReadiness(entry: ServerSummary, profile: Profile | undefined): ReadinessItem[] {
  const s = entry.server;
  const mods = profile?.mods.length ?? 0;
  const blocked = (s.pure_level ?? 0) >= 2 ? mods : (s.pure_level ?? 0) === 1 ? Math.min(mods, 1) : 0;
  const vramNeed = 5.2 + (profile?.kind === "Photo" ? 1.6 : 0) + s.clients / 400;
  const vram = Math.min(VRAM_TOTAL_GB, Math.round(vramNeed * 10) / 10);
  const crashes = s.key === "h9pt4c" ? 3 : 0;
  return [
    { id: "build", status: "ok", params: { build: s.enforce_build ?? 0 } },
    {
      id: "mods",
      status: blocked > 0 ? "warn" : "ok",
      params: { count: blocked, level: s.pure_level ?? 0 },
    },
    { id: "cache", status: "ok", params: { size: "2.1 GB" } },
    {
      id: "vram",
      status: vram >= VRAM_TOTAL_GB * 0.85 ? "warn" : "ok",
      params: { used: vram.toFixed(1), total: VRAM_TOTAL_GB },
    },
    { id: "crashes", status: crashes > 0 ? "danger" : "ok", params: { count: crashes } },
  ];
}

const minutesAgo = (m: number) => new Date(Date.now() - m * 60_000).toISOString();

export const MOCK_NOTIFICATIONS: AppNotification[] = [
  {
    id: "n1",
    kind: "server_change",
    key: "pureLevelChanged",
    params: { server: "Crown Valley RP", level: 2 },
    at: minutesAgo(6),
    read: false,
  },
  {
    id: "n2",
    kind: "slot_free",
    key: "slotFree",
    params: { server: "Harbor Patrol 911", count: 3 },
    at: minutesAgo(27),
    read: false,
  },
  {
    id: "n3",
    kind: "fivem_update",
    key: "fivemUpdated",
    params: { build: "12913" },
    at: minutesAgo(190),
    read: true,
  },
  {
    id: "n4",
    kind: "crash",
    key: "crashDetected",
    params: { server: "Harbor Patrol 911" },
    at: minutesAgo(26 * 60),
    read: true,
  },
];
