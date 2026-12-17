import { useTranslation } from "react-i18next";
import { i18n } from "@/i18n";
import { errorCode, isErrorPayload } from "./api";
import ar from "./i18n/ar.json";
import en from "./i18n/en.json";

/**
 * The Files section keeps its strings in its own i18next namespace (`files:`), because
 * `ui/src/i18n/{en,ar}.json` belong to the manager (docs/requests/files.md §5).
 */
export function ensureFilesStrings() {
  if (!i18n.isInitialized) return;
  if (!i18n.hasResourceBundle("en", "files")) i18n.addResourceBundle("en", "files", en, true, true);
  if (!i18n.hasResourceBundle("ar", "files")) i18n.addResourceBundle("ar", "files", ar, true, true);
}

/** Readable text for an IPC error (`ErrorPayload.code` → `files:errors.<code with _>`). */
export function useErrorText() {
  const { t } = useTranslation();
  return (e: unknown): string => {
    const code = errorCode(e);
    const detail = isErrorPayload(e) ? (e.detail ?? "") : e instanceof Error ? e.message : String(e);
    const exact = `files:errors.${code.replace(/\./g, "_")}`;
    if (i18n.exists(exact)) return t(exact, { detail });
    if (code.startsWith("files.sidecar.")) return t("files:errors.sidecar_generic", { detail });
    return t("files:errors.unknown", { detail: detail || code });
  };
}
