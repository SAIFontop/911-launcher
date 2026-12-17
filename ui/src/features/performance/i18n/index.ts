import { useTranslation } from "react-i18next";
import { i18n } from "@/i18n";
import ar from "./ar.json";
import en from "./en.json";

/**
 * The performance section's strings live in their own namespace ("perf") so this section can ship
 * without editing the shared en.json/ar.json (docs/requests/perf.md asks the manager to fold them in
 * or keep the namespace). Same parity rules — see perf-i18n.test.ts.
 */
export const PERF_NS = "perf";
export const perfResources = { en, ar } as const;

let registered = false;
export function registerPerfI18n() {
  if (registered) return;
  for (const [lng, bundle] of Object.entries(perfResources)) i18n.addResourceBundle(lng, PERF_NS, bundle, true, false);
  registered = true;
}

/** `tp("live.chartTitle")` — the section's translate function. */
export function usePerfT() {
  registerPerfI18n();
  const { t, i18n: inst } = useTranslation(PERF_NS);
  return { tp: t, lang: inst.language };
}

/** Outside React (toasts). */
export const tpx = (key: string, opts?: Record<string, unknown>) => {
  registerPerfI18n();
  return i18n.t(key, { ns: PERF_NS, ...opts });
};

/** `game.preset_low` → `game_preset_low` (dots would nest). */
export const tweakKey = (id: string) => id.replace(/\./g, "_");
