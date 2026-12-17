import i18n from "i18next";
import { initReactI18next } from "react-i18next";
import ar from "./ar.json";
import en from "./en.json";

export const resources = { en: { translation: en }, ar: { translation: ar } } as const;
export type Lang = keyof typeof resources;

export function initI18n(lng: Lang) {
  if (!i18n.isInitialized) {
    void i18n.use(initReactI18next).init({
      resources,
      lng,
      fallbackLng: "en",
      interpolation: { escapeValue: false },
      returnNull: false,
    });
  }
  applyDocumentLanguage(lng);
  return i18n;
}

/** Sets <html lang/dir> so the whole UI mirrors in Arabic. */
export function applyDocumentLanguage(lng: Lang) {
  const root = document.documentElement;
  root.lang = lng;
  root.dir = lng === "ar" ? "rtl" : "ltr";
}

export async function changeLanguage(lng: Lang) {
  await i18n.changeLanguage(lng);
  applyDocumentLanguage(lng);
}

export { i18n };
