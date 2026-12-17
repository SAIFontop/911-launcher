import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "@/design/fonts";
import "@/index.css";
import { usePrefs } from "@/app/store";
import { initI18n } from "@/i18n";
import { Overlay } from "./Overlay";

// Second window (crates/l911-perf/src/overlay.rs): transparent, always on top, click-through.
const prefs = usePrefs.getState();
initI18n(prefs.language);
document.documentElement.dataset.accent = prefs.accent;

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <Overlay />
  </StrictMode>,
);
