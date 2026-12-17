import type { Server } from "./models";

/** SYSTEM.md 2.1 ping colours: green < 60, yellow < 120, red ≥ 120. */
export type PingLevel = "ok" | "warn" | "danger" | "unknown";

export function pingLevel(ms: number | null | undefined): PingLevel {
  if (ms == null || Number.isNaN(ms)) return "unknown";
  if (ms < 60) return "ok";
  if (ms < 120) return "warn";
  return "danger";
}

/** Name shown in the UI: project name, else the plain hostname. */
export function displayName(s: Pick<Server, "project_name" | "name_plain">): string {
  return (s.project_name ?? s.name_plain).trim();
}

/** "hh:mm:ss" (or "mm:ss" under an hour). */
export function formatElapsed(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const pad = (n: number) => n.toString().padStart(2, "0");
  return h > 0 ? `${pad(h)}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`;
}

/** Deterministic 32-bit PRNG (mulberry32) seeded from a string. */
export function seededRandom(seed: string): () => number {
  let h = 1779033703 ^ seed.length;
  for (let i = 0; i < seed.length; i++) {
    h = Math.imul(h ^ seed.charCodeAt(i), 3432918353);
    h = (h << 13) | (h >>> 19);
  }
  let a = h >>> 0;
  return () => {
    a |= 0;
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** `#rrggbb` → `rgba(r,g,b,a)` */
export function withAlpha(hex: string, alpha: number): string {
  const m = /^#?([0-9a-f]{6})$/i.exec(hex.trim());
  if (!m) return hex;
  const n = parseInt(m[1], 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${alpha})`;
}

/**
 * Converts vertical wheel movement into horizontal scroll for strips
 * (DESIGN.md §8 favorites). RTL scrollLeft is negative in Chromium.
 */
export function wheelToHorizontal(deltaX: number, deltaY: number, rtl: boolean): number {
  const d = Math.abs(deltaY) > Math.abs(deltaX) ? deltaY : deltaX;
  return rtl ? -d : d;
}
