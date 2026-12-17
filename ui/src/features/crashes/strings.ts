import { useTranslation } from "react-i18next";
import { i18n } from "@/i18n";
import ar from "./i18n/ar.json";
import en from "./i18n/en.json";

/**
 * The crash section's strings live in their own bundle (namespace `crashes`) because
 * the global `src/i18n/*.json` belong to the shell (see docs/requests/crash.md).
 * `crashes.test.ts` checks parity and that every `ct("…")` key exists.
 */
export const NS = "crashes";
export const bundles = { en, ar } as const;

export function ensureCrashStrings() {
  for (const lng of Object.keys(bundles) as (keyof typeof bundles)[]) {
    if (!i18n.hasResourceBundle(lng, NS)) i18n.addResourceBundle(lng, NS, bundles[lng], true, true);
  }
}

/** `ct` = translate inside the crash namespace; `t` stays the global one. */
export function useCrashT() {
  ensureCrashStrings();
  const { t: ct, i18n: inst } = useTranslation(NS);
  const { t } = useTranslation();
  // Loosely typed alias for plain helpers in model.ts (i18next's TFunction overloads are too strict there).
  const tr = ct as unknown as (key: string, opts?: Record<string, unknown>) => string;
  return { ct, t, tr, lang: (inst.language === "ar" ? "ar" : "en") as "en" | "ar" };
}
