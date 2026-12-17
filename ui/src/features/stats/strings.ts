import { useTranslation } from "react-i18next";
import { i18n } from "@/i18n";
import ar from "./i18n/ar.json";
import en from "./i18n/en.json";

/**
 * The stats section's strings live in their own bundle (namespace `stats`), like crashes and
 * performance, because the global `src/i18n/*.json` belong to the shell.
 * `stats.test.ts` checks parity and that every `st("…")` key exists.
 */
export const NS = "stats";
export const bundles = { en, ar } as const;

export function ensureStatsStrings() {
  for (const lng of Object.keys(bundles) as (keyof typeof bundles)[]) {
    if (!i18n.hasResourceBundle(lng, NS)) i18n.addResourceBundle(lng, NS, bundles[lng], true, true);
  }
}

export type Tr = (key: string, opts?: Record<string, unknown>) => string;

/** `st` = translate inside the stats namespace; `t` stays the global one. */
export function useStatsT() {
  ensureStatsStrings();
  const { t: st, i18n: inst } = useTranslation(NS);
  const { t } = useTranslation();
  // Loosely typed alias for plain helpers in format.ts.
  const tr = st as unknown as Tr;
  return { st, t, tr, lang: (inst.language === "ar" ? "ar" : "en") as "en" | "ar" };
}
