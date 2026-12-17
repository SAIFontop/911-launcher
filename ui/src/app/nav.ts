import {
  ChartColumn,
  FolderTree,
  Gauge,
  Hexagon,
  Info,
  Play,
  Radar,
  Settings,
  TriangleAlert,
  Wrench,
  type LucideIcon,
} from "lucide-react";

export type SectionId = "play" | "servers" | "mods" | "files" | "repair" | "crashes" | "performance" | "stats" | "settings" | "about";

export interface NavEntry {
  id: SectionId;
  path: string;
  icon: LucideIcon;
}

/** Rail order (DESIGN.md §7). Settings sits at the bottom. */
export const NAV: NavEntry[] = [
  { id: "play", path: "/", icon: Play },
  { id: "servers", path: "/servers", icon: Radar },
  { id: "mods", path: "/mods", icon: Hexagon },
  { id: "files", path: "/files", icon: FolderTree },
  { id: "repair", path: "/repair", icon: Wrench },
  { id: "crashes", path: "/crashes", icon: TriangleAlert },
  { id: "performance", path: "/performance", icon: Gauge },
  { id: "stats", path: "/stats", icon: ChartColumn },
];

export const SETTINGS_NAV: NavEntry = { id: "settings", path: "/settings", icon: Settings };

/** Bottom group, above Settings: version, components, credits and licences. */
export const ABOUT_NAV: NavEntry = { id: "about", path: "/about", icon: Info };

export const ALL_NAV = [...NAV, ABOUT_NAV, SETTINGS_NAV];
