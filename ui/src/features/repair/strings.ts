import { useTranslation } from "react-i18next";
import { i18n } from "@/i18n";
import ar from "./i18n/ar.json";
import en from "./i18n/en.json";

/**
 * The repair section's strings live in their own bundle (namespace `repair`), like the crash
 * section's: the global `src/i18n/*.json` belong to the shell. Check and fix ids contain dots
 * (`checks` → `fivem.ini` → `ok`); i18next's nested lookup finds such keys, and `repair.test.ts`
 * checks that every key the backend can send resolves in both languages.
 */
export const NS = "repair";
export const bundles = { en, ar } as const;

export function ensureRepairStrings() {
  for (const lng of Object.keys(bundles) as (keyof typeof bundles)[]) {
    if (!i18n.hasResourceBundle(lng, NS)) i18n.addResourceBundle(lng, NS, bundles[lng], true, true);
  }
}

export type Translate = (key: string, opts?: Record<string, unknown>) => string;

/** `rt` = translate inside the repair namespace; `t` stays the global one. */
export function useRepairT() {
  ensureRepairStrings();
  const { t: rt, i18n: inst } = useTranslation(NS);
  const { t } = useTranslation();
  const tr = rt as unknown as Translate;
  return { rt, t, tr, lang: (inst.language === "ar" ? "ar" : "en") as "en" | "ar" };
}
