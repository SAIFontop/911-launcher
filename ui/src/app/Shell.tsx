import { Outlet, useNavigate, useRouterState } from "@tanstack/react-router";
import { Blocks, Languages, Palette, Play, Radar } from "lucide-react";
import { motion } from "motion/react";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { CommandPalette, Emblem, pageTransition, RailItem, Toaster, type CommandGroup } from "@/design";
import { isRealData, useServers } from "@/lib/data";
import { commands as serverCommands, type ServerRow } from "@/features/servers/ipc.gen";
import { displayName } from "@/lib/format";
import { usePlaySession } from "@/features/play/session";
import { ABOUT_NAV, ALL_NAV, NAV, SETTINGS_NAV } from "./nav";
import { ACCENTS, usePrefs, useUi } from "./store";
import { TitleBar } from "./TitleBar";
import { syncAppLanguage, updateNotices } from "./syncAppSettings";
import { useSelectedServer } from "./useSelectedServer";

function AppRail() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const path = useRouterState({ select: (s) => s.location.pathname });
  const running = usePlaySession((s) => s.state.phase !== "ready");
  const isActive = (p: string) => (p === "/" ? path === "/" : path.startsWith(p));

  return (
    <nav aria-label={t("nav.label")} className="relative z-30 flex w-rail shrink-0 flex-col border-e border-line bg-bg-raised">
      <div data-tauri-drag-region className="flex h-titlebar shrink-0 items-center justify-center border-b border-line">
        <Emblem className="pointer-events-none size-7" />
      </div>
      <div className="flex flex-1 flex-col gap-1 py-3">
        {NAV.map((n) => (
          <RailItem
            key={n.id}
            label={t(`nav.${n.id}`)}
            icon={<n.icon />}
            active={isActive(n.path)}
            badge={n.id === "play" && running && !isActive("/")}
            onClick={() => void navigate({ to: n.path })}
          />
        ))}
      </div>
      <div className="flex flex-col gap-1 border-t border-line py-3">
        <RailItem
          label={t(`nav.${ABOUT_NAV.id}`)}
          icon={<ABOUT_NAV.icon />}
          active={isActive(ABOUT_NAV.path)}
          onClick={() => void navigate({ to: ABOUT_NAV.path })}
        />
        <RailItem
          label={t(`nav.${SETTINGS_NAV.id}`)}
          icon={<SETTINGS_NAV.icon />}
          active={isActive(SETTINGS_NAV.path)}
          onClick={() => void navigate({ to: SETTINGS_NAV.path })}
        />
      </div>
    </nav>
  );
}

/** Palette server search over the whole list (`plugin:l911-servers|list`, < 50 ms on ~29k servers). */
function useServerSearch(query: string) {
  const [debounced, setDebounced] = useState(query);
  useEffect(() => {
    const id = setTimeout(() => setDebounced(query.trim()), 150);
    return () => clearTimeout(id);
  }, [query]);
  return useQuery({
    queryKey: ["palette-servers", debounced],
    queryFn: () => serverCommands.list(debounced, {}, "relevance", { offset: 0, limit: 8 }),
    enabled: isRealData && debounced.length >= 2,
    staleTime: 15_000,
    placeholderData: (prev) => prev,
  });
}

const rowName = (r: ServerRow) => r.project_name || r.name_plain;

function usePaletteGroups(query: string): CommandGroup[] {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const servers = useServers();
  const selectServer = usePrefs((s) => s.selectServer);
  const language = usePrefs((s) => s.language);
  const setLanguage = usePrefs((s) => s.setLanguage);
  const accent = usePrefs((s) => s.accent);
  const setAccent = usePrefs((s) => s.setAccent);
  const { entry } = useSelectedServer();
  const play = usePlaySession((s) => s.play);
  const phase = usePlaySession((s) => s.state.phase);
  const profileId = usePrefs((s) => (entry ? (s.profileByServer[entry.server.key] ?? null) : null));
  const search = useServerSearch(query);
  const searching = isRealData && query.trim().length >= 2;
  const found = searching ? search.data?.rows : undefined;

  return useMemo(() => {
    const groups: CommandGroup[] = [];
    const actions: CommandGroup = { id: "actions", label: t("palette.groups.actions"), items: [] };
    if (entry && phase === "ready") {
      actions.items.push({
        id: "play",
        label: t("palette.actions.play", { server: displayName(entry.server) }),
        icon: <Play />,
        keywords: ["play", "launch", "join"],
        onSelect: () => {
          void navigate({ to: "/" });
          play({ serverKey: entry.server.key, serverName: displayName(entry.server), profileId });
        },
      });
    }
    actions.items.push({
      id: "language",
      label: language === "en" ? t("palette.actions.toArabic") : t("palette.actions.toEnglish"),
      icon: <Languages />,
      keywords: ["language", "arabic", "english", "rtl"],
      onSelect: () => {
        setLanguage(language === "en" ? "ar" : "en");
      },
    });
    actions.items.push({
      id: "accent",
      label: t("palette.actions.accent"),
      icon: <Palette />,
      keywords: ["accent", "color", "theme"],
      hint: t(`settings.accent.${ACCENTS[(ACCENTS.indexOf(accent) + 1) % ACCENTS.length]}`),
      onSelect: () => setAccent(ACCENTS[(ACCENTS.indexOf(accent) + 1) % ACCENTS.length]),
    });
    if (import.meta.env.DEV) {
      actions.items.push({
        id: "gallery",
        label: t("palette.actions.gallery"),
        icon: <Blocks />,
        keywords: ["design", "components"],
        onSelect: () => void navigate({ to: "/design" }),
      });
    }
    groups.push(actions);

    groups.push({
      id: "nav",
      label: t("palette.groups.navigate"),
      items: ALL_NAV.map((n) => ({
        id: `nav-${n.id}`,
        label: t(`nav.${n.id}`),
        icon: <n.icon />,
        keywords: [n.id],
        hint: t("palette.goTo"),
        onSelect: () => void navigate({ to: n.path }),
      })),
    });

    if (found) {
      groups.push({
        id: "servers",
        label: t("palette.groups.servers"),
        presearched: true,
        items: found.map((r) => ({
          id: `srv-${r.key}`,
          label: rowName(r),
          icon: <Radar />,
          hint: (
            <span className="font-mono tnum">
              {r.clients}/{r.max_clients}
            </span>
          ),
          onSelect: () => {
            selectServer(r.key);
            void navigate({ to: "/" });
          },
        })),
      });
    } else if (servers.data && !searching) {
      groups.push({
        id: "servers",
        label: t("palette.groups.servers"),
        items: servers.data.map((s) => ({
          id: `srv-${s.server.key}`,
          label: displayName(s.server),
          icon: <Radar />,
          keywords: [...s.server.tags, s.server.key, s.server.framework],
          hint: (
            <span className="font-mono tnum">
              {s.server.clients}/{s.server.max_clients}
            </span>
          ),
          onSelect: () => {
            selectServer(s.server.key);
            void navigate({ to: "/" });
          },
        })),
      });
    }
    return groups;
  }, [t, entry, phase, language, accent, servers.data, found, searching, navigate, play, profileId, setLanguage, setAccent, selectServer]);
}

export function Shell() {
  const { t } = useTranslation();
  const path = useRouterState({ select: (s) => s.location.pathname });
  const paletteOpen = useUi((s) => s.paletteOpen);
  const setPaletteOpen = useUi((s) => s.setPaletteOpen);
  const [query, setQuery] = useState("");
  const groups = usePaletteGroups(query);

  useEffect(() => syncAppLanguage(), []);
  useEffect(() => updateNotices(), []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setPaletteOpen(!useUi.getState().paletteOpen);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [setPaletteOpen]);

  return (
    <div className="flex h-full w-full overflow-hidden bg-bg">
      <AppRail />
      <div className="flex min-w-0 flex-1 flex-col">
        <TitleBar />
        <main className="relative min-h-0 flex-1 overflow-hidden">
          <motion.div key={path} className="absolute inset-0" {...pageTransition}>
            <Outlet />
          </motion.div>
        </main>
      </div>
      <CommandPalette
        open={paletteOpen}
        onOpenChange={setPaletteOpen}
        groups={groups}
        placeholder={t("palette.placeholder")}
        emptyLabel={t("palette.empty")}
        hints={{ navigate: t("palette.hint.navigate"), select: t("palette.hint.select"), close: t("palette.hint.close") }}
        onQueryChange={setQuery}
      />
      <Toaster closeLabel={t("common.dismiss")} />
    </div>
  );
}
