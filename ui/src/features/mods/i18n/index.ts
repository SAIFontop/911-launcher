import { useTranslation } from "react-i18next";
import { i18n } from "@/i18n";
import ar from "./ar.json";
import en from "./en.json";

/**
 * The mods section's strings live in their own namespace ("mods"), like perf, so the section ships
 * without editing the shared en.json/ar.json. Parity rules: mods-i18n.test.ts.
 */
export const MODS_NS = "mods";
export const modsResources = { en, ar } as const;

let registered = false;
export function registerModsI18n() {
  if (registered) return;
  for (const [lng, bundle] of Object.entries(modsResources)) i18n.addResourceBundle(lng, MODS_NS, bundle, true, false);
  registered = true;
}

/** `tm("list.empty")` — the section's translate function. */
export function useModsT() {
  registerModsI18n();
  const { t, i18n: inst } = useTranslation(MODS_NS);
  return { tm: t, lang: inst.language, ar: inst.language === "ar" };
}

/** Outside React (toasts). */
export const tmx = (key: string, opts?: Record<string, unknown>) => {
  registerModsI18n();
  return i18n.t(key, { ns: MODS_NS, ...opts });
};

/** Text with an Arabic variant (schemas, presets). */
export const pick = (t: { en: string; ar?: string | null } | undefined | null, lang: string) => (t ? (lang === "ar" && t.ar ? t.ar : t.en) : "");
