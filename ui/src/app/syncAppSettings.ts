import { toast } from "@/design";
import { i18n } from "@/i18n";
import { listen } from "@tauri-apps/api/event";
import { commands as core, UPDATE_EVENT, type UpdateStatus } from "@/lib/ipc/core.gen";
import { hasBackend } from "@/lib/ipc/backend";
import { usePrefs } from "./store";

/**
 * Keeps `settings/app.json` → `language` equal to the UI language, so what the backend shows on its
 * own (tray menu, SYSTEM.md 1.1) speaks the same language. Desktop app only; failures are ignored.
 */
export function syncAppLanguage(): () => void {
  if (!hasBackend()) return () => {};
  const push = async (language: string) => {
    try {
      const current = (await core.coreSettingsGet("app")) as Record<string, unknown> | null;
      if (current && current.language !== language) await core.coreSettingsSet("app", { ...current, language } as never);
    } catch {
      /* settings unavailable: the tray keeps its previous language */
    }
  };
  void push(usePrefs.getState().language);
  return usePrefs.subscribe((s, prev) => {
    if (s.language !== prev.language) void push(s.language);
  });
}

/**
 * The backend checks the update channel 30 s after start and every 6 hours (`update.rs`) and emits
 * `UPDATE_EVENT` only when a newer version exists. Shown as a toast unless the user turned it off
 * (Settings › Updates).
 */
export function updateNotices(): () => void {
  if (!hasBackend()) return () => {};
  let stop: (() => void) | null = null;
  let cancelled = false;
  void listen<UpdateStatus>(UPDATE_EVENT, ({ payload }) => {
    if (!usePrefs.getState().autoUpdateCheck) return;
    toast({ tone: "info", title: i18n.t("settings.updates.foundTitle", { version: payload.version ?? "" }), description: i18n.t("settings.updates.foundLine") });
  }).then((un) => {
    if (cancelled) un();
    else stop = un;
  });
  return () => {
    cancelled = true;
    stop?.();
  };
}
