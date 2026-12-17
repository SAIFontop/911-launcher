import { useNavigate } from "@tanstack/react-router";
import { ChevronLeft, ChevronRight, CircleStop, Copy, Ellipsis, Info, MonitorPlay, Power } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import {
  AddCard,
  Button,
  cn,
  Dialog,
  HeroBackdrop,
  IconButton,
  Menu,
  MenuContent,
  MenuItem,
  MenuSeparator,
  MenuTrigger,
  PlayButton,
  PreflightPanel,
  ProfileSwitcher,
  SectionLabel,
  ServerCard,
  ServerDrawer,
  ServerHero,
  SirenEdge,
  Skeleton,
  toast,
  type PreflightLine,
} from "@/design";
import { useFavorites, useProfiles, useReadiness, useServerPing, useServers } from "@/lib/data";
import { displayName, wheelToHorizontal } from "@/lib/format";
import type { ReadinessId, ReadinessItem } from "@/lib/models";
import { usePrefs, useDir } from "@/app/store";
import { useSelectedServer } from "@/app/useSelectedServer";
import { isBusy, preflightProgress } from "./preflight";
import { PreflightDrawer } from "./PreflightDrawer";
import { lineStatus, panelTone } from "./readiness";
import { usePlaySession } from "./session";

function lineValue(item: ReadinessItem, t: TFunction): string {
  if (item.status === "unknown") return "—";
  switch (item.id) {
    case "build":
      return `b${item.params.build}`;
    case "mods":
      return item.status === "ok" ? t("ready.mods.allowed") : t("ready.mods.paused", { count: Number(item.params.count) });
    case "cache":
      return String(item.params.size);
    case "vram":
      return `${item.params.used}/${item.params.total} GB`;
    case "crashes":
      return String(item.params.count);
  }
}

function FavoritesStrip({ selectedKey, onSelect }: { selectedKey: string | null; onSelect(key: string): void }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const dir = useDir();
  const servers = useServers();
  const favorites = useFavorites();
  const ref = useRef<HTMLDivElement>(null);
  const [edges, setEdges] = useState({ start: false, end: false });

  const entries = (favorites.data ?? [])
    .map((f) => servers.data?.find((s) => s.server.key === f.server_key))
    .filter((e): e is NonNullable<typeof e> => !!e);

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const update = () => {
      const max = el.scrollWidth - el.clientWidth;
      const pos = Math.abs(el.scrollLeft);
      setEdges({ start: pos > 4, end: pos < max - 4 });
    };
    const onWheel = (e: WheelEvent) => {
      if (el.scrollWidth <= el.clientWidth) return;
      e.preventDefault();
      el.scrollBy({ left: wheelToHorizontal(e.deltaX, e.deltaY, dir === "rtl"), behavior: "auto" });
    };
    update();
    el.addEventListener("wheel", onWheel, { passive: false });
    el.addEventListener("scroll", update, { passive: true });
    const ro = new ResizeObserver(update);
    ro.observe(el);
    return () => {
      el.removeEventListener("wheel", onWheel);
      el.removeEventListener("scroll", update);
      ro.disconnect();
    };
  }, [dir, entries.length]);

  const page = (forward: boolean) => {
    const el = ref.current;
    if (!el) return;
    const sign = (forward ? 1 : -1) * (dir === "rtl" ? -1 : 1);
    el.scrollBy({ left: sign * 500, behavior: "smooth" });
  };

  const loading = servers.isLoading || favorites.isLoading;
  return (
    <section className="flex flex-col gap-3">
      <SectionLabel
        rule
        trailing={
          <span className="flex gap-1">
            <IconButton label={t("play.scrollBack")} disabled={!edges.start} onClick={() => page(false)} className="size-7">
              <ChevronLeft className="rtl:rotate-180" strokeWidth={1.75} />
            </IconButton>
            <IconButton label={t("play.scrollForward")} disabled={!edges.end} onClick={() => page(true)} className="size-7">
              <ChevronRight className="rtl:rotate-180" strokeWidth={1.75} />
            </IconButton>
          </span>
        }
      >
        <span className="flex items-center gap-2">
          {t("play.favorites")}
          <span className="font-mono text-text-3">{entries.length || ""}</span>
        </span>
      </SectionLabel>
      <div className="relative -ms-1 -me-14">
        <div
          ref={ref}
          className={cn(
            "no-scrollbar flex gap-3 overflow-x-auto py-1 ps-1 pe-14",
            edges.end && "[mask-image:linear-gradient(to_right,#000_calc(100%-120px),transparent)] rtl:[mask-image:linear-gradient(to_left,#000_calc(100%-120px),transparent)]",
          )}
        >
          {loading &&
            Array.from({ length: 4 }, (_, i) => <Skeleton key={i} className="h-[120px] w-[240px] shrink-0" rounded="lg" />)}
          {entries.map((e) => (
            <ServerCard key={e.server.key} entry={e} selected={e.server.key === selectedKey} onSelect={() => onSelect(e.server.key)} />
          ))}
          {!loading && <AddCard label={t("play.add")} onClick={() => void navigate({ to: "/servers" })} />}
        </div>
      </div>
    </section>
  );
}

export function PlayPage() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const selected = useSelectedServer().entry;
  // The list carries only a cached ping; the selected server is measured (live while connected).
  const ping = useServerPing(selected?.server.key ?? null);
  const entry = selected && ping.data != null ? { ...selected, ping_ms: ping.data } : selected;
  const selectServer = usePrefs((s) => s.selectServer);
  const profiles = useProfiles();
  const favorites = useFavorites();
  const storedProfile = usePrefs((s) => (entry ? s.profileByServer[entry.server.key] : undefined));
  const setProfile = usePrefs((s) => s.setProfile);
  const session = usePlaySession();
  const [detail, setDetail] = useState<ReadinessId | null>(null);
  const [serverOpen, setServerOpen] = useState(false);

  const favProfile = favorites.data?.find((f) => f.server_key === entry?.server.key)?.profile_id ?? null;
  const profileId = storedProfile ?? favProfile ?? profiles.data?.[1]?.id ?? null;
  const readiness = useReadiness(entry?.server.key ?? null, profileId);

  // A launch belongs to the server it started on; switching servers shows that server idle.
  const sessionHere = session.serverKey === entry?.server.key;
  const phase = sessionHere ? session.state.phase : "ready";
  const otherBusy = !sessionHere && session.state.phase !== "ready";
  const busy = isBusy(phase);

  const lines: PreflightLine[] | null = readiness.data
    ? readiness.data.map((item) => ({
        id: item.id,
        label: t(`ready.${item.id}.label`),
        value: lineValue(item, t),
        status: lineStatus(item, phase, session.state.steps),
      }))
    : null;

  const tone = panelTone(readiness.data, phase);
  const warnCount = readiness.data?.filter((i) => i.status === "warn" || i.status === "danger").length ?? 0;
  const panelTitle =
    phase === "running"
      ? t("play.button.running")
      : busy
        ? t(`play.phase.${phase}`)
        : warnCount > 0
          ? t("ready.titleWarn", { count: warnCount })
          : t("ready.title");

  const onPlay = () => {
    if (!entry) return;
    session.play({ serverKey: entry.server.key, serverName: displayName(entry.server), profileId });
  };

  const current = session.state.current;

  return (
    <div className="relative h-full overflow-hidden" data-page="play">
      {entry ? <HeroBackdrop entry={entry} /> : <div className="absolute inset-0 bg-bg" />}
      <SirenEdge />

      <div className="relative z-10 flex h-full flex-col px-14 pt-10 pb-7">
        <div className="flex min-h-0 flex-1 items-end gap-10 pb-9">
          <div className="min-w-0 flex-1">
            {entry ? (
              <ServerHero
                entry={entry}
                actions={
                  <>
                    <PlayButton
                      state={phase}
                      progress={preflightProgress(session.state)}
                      stepLabel={current ? t(`preflight.step.${current}`) : undefined}
                      runningSince={session.state.gameStartedAt}
                      onPlay={onPlay}
                      disabled={otherBusy}
                    />
                    <ProfileSwitcher
                      profiles={profiles.data ?? []}
                      value={profileId}
                      onValueChange={(id) => setProfile(entry.server.key, id)}
                      disabled={busy || phase === "running"}
                    />
                    <Menu>
                      <MenuTrigger asChild>
                        <IconButton label={t("play.more")} tooltipSide="top">
                          <Ellipsis strokeWidth={1.75} />
                        </IconButton>
                      </MenuTrigger>
                      <MenuContent side="top">
                        <MenuItem icon={<Info strokeWidth={1.75} />} onSelect={() => setServerOpen(true)}>
                          {t("play.menu.details")}
                        </MenuItem>
                        <MenuItem
                          icon={<Copy strokeWidth={1.75} />}
                          onSelect={() => {
                            const addr = entry.server.endpoint?.address ?? "";
                            void navigator.clipboard?.writeText(`fivem://connect/${addr}`).catch(() => {});
                            toast({ tone: "ok", title: t("toast.copied"), description: addr });
                          }}
                        >
                          {t("play.menu.copyAddress")}
                        </MenuItem>
                        <MenuItem
                          icon={<MonitorPlay strokeWidth={1.75} />}
                          disabled={phase !== "ready"}
                          onSelect={() => toast({ tone: "info", title: t("toast.launchOnly") })}
                        >
                          {t("play.menu.launchOnly")}
                        </MenuItem>
                        {((busy && phase !== "launching") || (import.meta.env.DEV && phase === "running" && !!session.handle?.simulateExit)) && (
                          <MenuSeparator />
                        )}
                        {busy && phase !== "launching" && (
                          <MenuItem icon={<CircleStop strokeWidth={1.75} />} tone="danger" onSelect={() => session.cancel()}>
                            {t("play.menu.cancel")}
                          </MenuItem>
                        )}
                        {import.meta.env.DEV && phase === "running" && session.handle?.simulateExit && (
                          <MenuItem icon={<Power strokeWidth={1.75} />} onSelect={() => session.simulateExit()}>
                            {t("play.menu.simulateExit")}
                          </MenuItem>
                        )}
                      </MenuContent>
                    </Menu>
                  </>
                }
              />
            ) : (
              <div className="flex flex-col gap-5">
                <div className="flex gap-2">
                  <Skeleton className="h-7 w-20" rounded="sm" />
                  <Skeleton className="h-7 w-24" rounded="sm" />
                  <Skeleton className="h-7 w-16" rounded="sm" />
                </div>
                <Skeleton className="h-14 w-[520px]" />
                <Skeleton className="h-4 w-72" rounded="sm" />
                <Skeleton className="mt-2 h-16 w-[220px]" />
              </div>
            )}
          </div>
          <PreflightPanel title={panelTitle} tone={tone} lines={lines} onSelect={(id) => setDetail(id as ReadinessId)} />
        </div>

        <FavoritesStrip selectedKey={entry?.server.key ?? null} onSelect={selectServer} />
      </div>

      <PreflightDrawer
        item={readiness.data?.find((r) => r.id === detail) ?? null}
        open={detail !== null}
        onOpenChange={(o) => !o && setDetail(null)}
        steps={sessionHere ? session.state.steps : null}
        onOpenSection={(path) => {
          setDetail(null);
          void navigate({ to: path });
        }}
      />
      <Dialog
        open={sessionHere && session.state.confirm === "game_running"}
        onOpenChange={(o) => !o && void session.cancel()}
        title={t("play.confirmRunning.title")}
        description={t("play.confirmRunning.body")}
        closeLabel={t("common.close")}
        footer={
          <>
            <Button variant="ghost" onClick={() => void session.cancel()}>
              {t("play.confirmRunning.cancel")}
            </Button>
            <Button variant="primary" onClick={() => session.confirmRunning()}>
              {t("play.confirmRunning.join")}
            </Button>
          </>
        }
      />
      <ServerDrawer
        entry={entry}
        open={serverOpen}
        onOpenChange={setServerOpen}
        onPlay={() => {
          setServerOpen(false);
          if (phase === "ready" && !otherBusy) onPlay();
        }}
      />
    </div>
  );
}
