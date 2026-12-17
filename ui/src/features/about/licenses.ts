import type { Ecosystem, LicensedPackage } from "@/lib/ipc/core.gen";

/**
 * One spelling per licence choice: `MIT/Apache-2.0`, `Apache-2.0 / MIT` and `MIT OR Apache-2.0` are the
 * same offer. Plain OR-lists are split, sorted and re-joined; expressions with AND / WITH / nested
 * parentheses are kept as declared (only whitespace and outer parentheses are tidied).
 */
export function normalizeLicense(expr: string): string {
  let s = expr.trim().replace(/\s+/g, " ");
  while (/^\(.*\)$/.test(s) && balanced(s.slice(1, -1))) s = s.slice(1, -1).trim();
  if (/\b(AND|WITH)\b|[()]/.test(s)) return s;
  const parts = s.split(/\s*(?:\/|\bOR\b)\s*/).filter(Boolean);
  return [...new Set(parts)].sort((a, b) => a.localeCompare(b)).join(" OR ");
}

function balanced(s: string): boolean {
  let depth = 0;
  for (const c of s) {
    if (c === "(") depth++;
    else if (c === ")" && --depth < 0) return false;
  }
  return depth === 0;
}

export interface LicenseGroup {
  license: string;
  count: number;
}

/** Licences by package count, largest first; the tail beyond `top` is folded into one `other` group. */
export function groupLicenses(pkgs: LicensedPackage[], top = 6): { groups: LicenseGroup[]; other: number } {
  const counts = new Map<string, number>();
  for (const p of pkgs) {
    const k = normalizeLicense(p.license);
    counts.set(k, (counts.get(k) ?? 0) + 1);
  }
  const sorted = [...counts].map(([license, count]) => ({ license, count })).sort((a, b) => b.count - a.count || a.license.localeCompare(b.license));
  return { groups: sorted.slice(0, top), other: sorted.slice(top).reduce((n, g) => n + g.count, 0) };
}

export const ECOSYSTEMS: Ecosystem[] = ["rust", "npm", "dotnet"];

export function countBy(pkgs: LicensedPackage[]): Record<Ecosystem, number> {
  const out: Record<Ecosystem, number> = { rust: 0, npm: 0, dotnet: 0 };
  for (const p of pkgs) out[p.ecosystem]++;
  return out;
}

/** Case-insensitive match on name, version or licence. */
export function filterPackages(pkgs: LicensedPackage[], query: string, ecosystem: Ecosystem | "all" = "all"): LicensedPackage[] {
  const q = query.trim().toLowerCase();
  return pkgs.filter(
    (p) =>
      (ecosystem === "all" || p.ecosystem === ecosystem) &&
      (!q || p.name.toLowerCase().includes(q) || p.version.includes(q) || normalizeLicense(p.license).toLowerCase().includes(q)),
  );
}
