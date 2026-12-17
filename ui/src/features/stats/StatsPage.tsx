import { useNavigate } from "@tanstack/react-router";
import { ChartColumn, Ellipsis, FileJson, FileSpreadsheet, Lock, ScrollText, Trash2, TriangleAlert } from "lucide-react";
import { useMemo, useState } from "react";
import {
  Button,
  Dialog,
  EmptyState,
  IconButton,
  Menu,
  MenuContent,
  MenuItem,
  MenuLabel,
  MenuSeparator,
  MenuTrigger,
  PageHeader,
  Panel,
  Select,
  StatusPill,
  toast,
} from "@/design";
import { useSelectedServer } from "@/app/useSelectedServer";
import { CrashesPanel } from "./CrashesPanel";
import { EventLogDrawer } from "./EventLogDrawer";
import { Hero } from "./Hero";
import { PerfPanel } from "./PerfPanel";
import { PlaytimePanel } from "./PlaytimePanel";
import { SessionsPanel } from "./SessionsPanel";
import { TopServers } from "./TopServers";
import {
  useByBuild,
  useByPeriod,
  useByServer,
  useClear,
  useCrashes,
  useExport,
  useNow,
  usePerfTrend,
  useReveal,
  useServerArt,
  useSessions,
  useStatsLive,
  useStatus,
  useSummary,
} from "./hooks";
import type { ExportFormat, StatsRange } from "./ipc.gen";
import { RANGES, bucketFor, formatDuration } from "./format";
import { useStatsT } from "./strings";

const RANGE_KEY = "l911.stats.range";

function initialRange(): StatsRange {
  try {
    const v = localStorage.getItem(RANGE_KEY) as StatsRange | null;
    return v && RANGES.includes(v) ? v : "month";
  } catch {
    return "month";
  }
}

/**
 * DESIGN.md §9 Stats: a few big numbers on top, charts under them. Personal, not a widget grid:
 * the header wears the most played server's banner, the play time leads.
 */
export function StatsPage() {
  const { st, t, tr } = useStatsT();
  useStatsLive();
  const navigate = useNavigate();
  const [range, setRangeState] = useState<StatsRange>(initialRange);
  const setRange = (r: StatsRange) => {
    setRangeState(r);
    try {
      localStorage.setItem(RANGE_KEY, r);
    } catch {
      /* the choice is a convenience only */
    }
  };
  const [eventsOpen, setEventsOpen] = useState(false);
  const [clearOpen, setClearOpen] = useState(false);

  const status = useStatus();
  const summary = useSummary(range);
  const period = useByPeriod(range, bucketFor(range));
  const servers = useByServer(range);
  const builds = useByBuild(range);
  const crashes = useCrashes(range);
  const perf = usePerfTrend(range);
  const sessions = useSessions(range);
  const now = useNow().data ?? Date.now();
  const { entry } = useSelectedServer();

  const live = status.data?.live ?? null;
  const keys = useMemo(() => {
    const k = new Set<string>();
    for (const s of servers.data ?? []) if (s.server_key) k.add(s.server_key);
    for (const s of (sessions.data ?? []).slice(0, 12)) if (s.server_key) k.add(s.server_key);
    if (live?.server_key) k.add(live.server_key);
    return [...k].sort();
  }, [servers.data, sessions.data, live?.server_key]);
  const artQ = useServerArt(keys);
  const art = useMemo(() => new Map((artQ.data ?? []).map((a) => [a.key, a])), [artQ.data]);

  // The header wears the server you play most (else the one selected on Play).
  const topKey = summary.data?.top_server?.server_key ?? null;
  const topArt = topKey ? art.get(topKey) : undefined;
  const headerArt = topKey && topArt ? { seed: topKey, color: topArt.color, bannerUrl: topArt.bannerUrl } : entry ? { seed: entry.server.key, color: entry.color, bannerUrl: entry.server.banner_url } : null;

  const isEmpty = status.data != null && status.data.sessions === 0;
  const exportM = useExport();
  const reveal = useReveal();
  const clear = useClear();

  const doExport = (format: ExportFormat) =>
    exportM.mutate(
      { format, range },
      {
        onSuccess: (r) => {
          toast({ tone: "ok", title: st("export.done"), description: r.path.split(/[\\/]/).pop() });
          reveal.mutate(r.path);
        },
        onError: (e) => toast({ tone: "danger", title: st("export.fail"), description: String((e as { detail?: string }).detail ?? e) }),
      },
    );

  return (
    <div className="flex h-full flex-col">
      <PageHeader
        icon={<ChartColumn />}
        title={t("nav.stats")}
        description={t("pages.stats.description")}
        art={headerArt}
        tools={
          <>
            {live && (
              <StatusPill tone="ok" pulse>
                <span data-testid="stats-live">{`${st("header.playing")} · ${formatDuration(live.duration_s, tr)}`}</span>
              </StatusPill>
            )}
            <Select
              label={st("header.range")}
              value={range}
              onValueChange={(v) => setRange(v as StatsRange)}
              options={RANGES.map((r) => ({ value: r, label: st(`range.${r}`) }))}
            />
            <Menu>
              <MenuTrigger asChild>
                <IconButton label={st("header.more")} tooltipSide="bottom" data-testid="stats-menu">
                  <Ellipsis strokeWidth={1.75} />
                </IconButton>
              </MenuTrigger>
              <MenuContent align="end">
                <MenuItem icon={<FileSpreadsheet />} onSelect={() => doExport("csv")} disabled={isEmpty || exportM.isPending}>
                  {st("menu.csv")}
                </MenuItem>
                <MenuItem icon={<FileJson />} onSelect={() => doExport("json")} disabled={isEmpty || exportM.isPending}>
                  {st("menu.json")}
                </MenuItem>
                <MenuSeparator />
                <MenuItem icon={<ScrollText />} onSelect={() => setEventsOpen(true)}>
                  {st("menu.events")}
                </MenuItem>
                <MenuItem icon={<Trash2 />} tone="danger" onSelect={() => setClearOpen(true)} disabled={status.data != null && status.data.sessions + status.data.events + status.data.crashes === 0}>
                  {st("menu.clear")}
                </MenuItem>
                <MenuSeparator />
                <MenuLabel>
                  <span className="inline-flex items-center gap-1.5 normal-case">
                    <Lock size={12} strokeWidth={2} />
                    {st("menu.local")}
                  </span>
                </MenuLabel>
              </MenuContent>
            </Menu>
          </>
        }
      />
      <div className="min-h-0 flex-1 overflow-y-auto" data-testid="stats-scroll">
        {summary.isError ? (
          <EmptyState icon={<TriangleAlert />} title={st("error.load")} line={String((summary.error as { detail?: string }).detail ?? summary.error)} />
        ) : isEmpty ? (
          <Panel className="mx-10 mt-6 mb-10" data-testid="stats-empty">
            <EmptyState
              icon={<ChartColumn />}
              title={st("empty.title")}
              line={st("empty.line")}
              action={
                <div className="flex flex-col items-center gap-4">
                  <Button variant="secondary" onClick={() => void navigate({ to: "/servers" })}>
                    {st("empty.action")}
                  </Button>
                  <span className="inline-flex items-center gap-1.5 text-small text-text-3">
                    <Lock size={12} strokeWidth={2} />
                    {st("empty.private")}
                  </span>
                </div>
              }
            />
          </Panel>
        ) : (
          <>
            <Hero summary={summary.data} loading={summary.isLoading} />
            <div className="grid grid-cols-[minmax(0,1.6fr)_minmax(0,1fr)] gap-5 px-10">
              <PlaytimePanel period={period.data} loading={period.isLoading} />
              <TopServers servers={servers.data} art={art} loading={servers.isLoading} />
            </div>
            <div className="mt-5 grid grid-cols-[minmax(0,1.6fr)_minmax(0,1fr)] gap-5 px-10">
              <PerfPanel points={perf.data} loading={perf.isLoading} />
              <CrashesPanel breakdown={crashes.data} builds={builds.data} sessions={summary.data?.sessions ?? 0} art={art} loading={crashes.isLoading} />
            </div>
            <SessionsPanel sessions={sessions.data} art={art} now={now} loading={sessions.isLoading} onEventLog={() => setEventsOpen(true)} />
          </>
        )}
      </div>
      <EventLogDrawer open={eventsOpen} onOpenChange={setEventsOpen} />
      <Dialog
        open={clearOpen}
        onOpenChange={setClearOpen}
        title={st("clear.title")}
        description={st("clear.line")}
        closeLabel={st("clear.cancel")}
        footer={
          <>
            <Button variant="ghost" onClick={() => setClearOpen(false)}>
              {st("clear.cancel")}
            </Button>
            <Button
              variant="danger"
              icon={<Trash2 />}
              disabled={clear.isPending}
              data-testid="stats-clear-confirm"
              onClick={() =>
                clear.mutate(undefined, {
                  onSuccess: () => {
                    setClearOpen(false);
                    toast({ tone: "ok", title: st("clear.done") });
                  },
                  onError: (e) => toast({ tone: "danger", title: st("clear.fail"), description: String((e as { detail?: string }).detail ?? e) }),
                })
              }
            >
              {st("clear.confirm")}
            </Button>
          </>
        }
      />
    </div>
  );
}
