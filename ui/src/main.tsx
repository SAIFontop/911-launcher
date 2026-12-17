import { QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider } from "@tanstack/react-router";
import { MotionConfig } from "motion/react";
import { Direction } from "radix-ui";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./design/fonts";
import "./index.css";
import { router } from "./app/router";
import { usePrefs } from "./app/store";
import { TooltipProvider } from "./design";
import { changeLanguage, initI18n } from "./i18n";
import { queryClient } from "./lib/data";

const prefs = usePrefs.getState();
initI18n(prefs.language);
document.documentElement.dataset.accent = prefs.accent;

// Keep <html lang/dir> and the accent in step with preferences.
usePrefs.subscribe((s, prev) => {
  if (s.language !== prev.language) void changeLanguage(s.language);
  if (s.accent !== prev.accent) document.documentElement.dataset.accent = s.accent;
});

function Root() {
  const dir = usePrefs((s) => (s.language === "ar" ? "rtl" : "ltr"));
  return (
    <Direction.Provider dir={dir}>
      <MotionConfig reducedMotion="user">
        <TooltipProvider>
          <QueryClientProvider client={queryClient}>
            <RouterProvider router={router} />
          </QueryClientProvider>
        </TooltipProvider>
      </MotionConfig>
    </Direction.Provider>
  );
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <Root />
  </StrictMode>,
);
