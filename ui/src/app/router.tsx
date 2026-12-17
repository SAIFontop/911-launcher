import {
  createHashHistory,
  createRootRoute,
  createRoute,
  createRouter,
  lazyRouteComponent,
  type AnyRoute,
} from "@tanstack/react-router";
import { PlayPage } from "@/features/play/PlayPage";
import { ServersPage } from "@/features/servers/ServersPage";
import { ModsPage } from "@/features/mods/ModsPage";
import { FilesPage } from "@/features/files/FilesPage";
import { RepairPage } from "@/features/repair/RepairPage";
import { CrashesPage } from "@/features/crashes/CrashesPage";
import { PerformancePage } from "@/features/performance/PerformancePage";
import { StatsPage } from "@/features/stats/StatsPage";
import { SettingsPage } from "@/features/settings/SettingsPage";
import { AboutPage } from "@/features/about/AboutPage";
import { Shell } from "./Shell";

const rootRoute = createRootRoute({ component: Shell });

const page = (path: string, component: () => React.ReactNode) => createRoute({ getParentRoute: () => rootRoute, path, component });

const routes: AnyRoute[] = [
  page("/", PlayPage),
  page("/servers", ServersPage),
  page("/mods", ModsPage),
  page("/files", FilesPage),
  page("/repair", RepairPage),
  page("/crashes", CrashesPage),
  page("/performance", PerformancePage),
  page("/stats", StatsPage),
  page("/settings", SettingsPage),
  page("/about", AboutPage),
];

// Dev-only component gallery; the branch (and its chunk) is dropped from production builds.
if (import.meta.env.DEV) {
  routes.push(
    createRoute({
      getParentRoute: () => rootRoute,
      path: "/design",
      component: lazyRouteComponent(() => import("@/design/gallery/DesignGallery"), "DesignGallery"),
    }),
  );
}

// Hash history: works the same under Vite and Tauri's custom protocol.
export const router = createRouter({
  routeTree: rootRoute.addChildren(routes),
  history: createHashHistory(),
  defaultPreload: "intent",
});

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router;
  }
}
