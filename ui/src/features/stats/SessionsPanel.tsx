import { ScrollText } from "lucide-react";
import { Button, LiveDot, Panel, SectionLabel, ServerArt, Skeleton, Tag, cn } from "@/design";
import type { Session } from "./ipc.gen";
import type { ServerArtInfo } from "./source";
import { NO_SERVER_COLOR } from "./TopServers";
import { formatClock, formatDate, formatDuration, relativeDay } from "./format";
import { useStatsT } from "./strings";

export const RECENT_SESSIONS = 8;

/** The latest sessions as a timeline strip: banner, server, when, how long, how it ran, how it ended. */
export function SessionsPanel({
  sessions,
  art,
  now,
  loading,
  onEventLog,
}: {
  sessions: Session[] | undefined;
  art: Map<string, ServerArtInfo>;
  now: number;
  loading: boolean;
  onEventLog(): void;
}) {
  const { st, tr, lang } = useStatsT();
  const rows = (sessions ?? []).slice(0, RECENT_SESSIONS);
  return (
    <Panel className="mx-10 mt-5 mb-10 flex flex-col" data-testid="stats-sessions">
      <div className="flex h-12 shrink-0 items-center gap-3 border-b border-line ps-5 pe-3">
        <SectionLabel className="flex-1">{st("sessions.title")}</SectionLabel>
        <Button variant="ghost" size="sm" icon={<ScrollText />} onClick={onEventLog}>
          {st("sessions.eventLog")}
        </Button>
      </div>
      <ol className="flex flex-col py-1">
        {loading && !sessions
          ? [0, 1, 2].map((i) => (
              <li key={i} className="px-5 py-2">
                <Skeleton className="h-10" />
              </li>
            ))
          : rows.map((s) => {
              const a = s.server_key ? art.get(s.server_key) : undefined;
              const live = s.ended_at == null;
              const rel = relativeDay(s.started_at, now);
              const day = rel ? st(`sessions.${rel}`) : formatDate(s.started_at, lang, { weekday: "short", day: "numeric", month: "short" });
              return (
                <li key={s.id} className="grid grid-cols-[72px_minmax(0,1fr)_120px_88px_150px] items-center gap-4 px-5 py-2 transition-colors duration-(--dur-fast) hover:bg-hover">
                  <div className="relative h-10 overflow-hidden rounded-sm border border-line">
                    <ServerArt seed={s.server_key ?? "menu"} color={a?.color ?? NO_SERVER_COLOR} bannerUrl={a?.bannerUrl} compact />
                  </div>
                  <div className="flex min-w-0 flex-col">
                    <span className="truncate text-body font-medium text-text">{s.server_name ?? a?.name ?? st("sessions.noServer")}</span>
                    <span className="truncate text-small text-text-3">
                      {day}
                      <span className="tnum">{` · ${formatClock(s.started_at, lang)}`}</span>
                    </span>
                  </div>
                  <span className="text-body font-medium text-text tnum">{formatDuration(s.duration_s, tr)}</span>
                  <span className="text-small text-text-2 tnum">{s.avg_fps == null
                      ? "—"
                      : s.avg_ping != null
                        ? st("sessions.fpsPing", { fps: Math.round(s.avg_fps), ms: Math.round(s.avg_ping) })
                        : st("sessions.fps", { fps: Math.round(s.avg_fps) })}</span>
                  <div className="flex justify-end">
                    {live ? (
                      <Tag tone="ok" icon={<LiveDot />}>
                        {st("sessions.live")}
                      </Tag>
                    ) : (
                      <Tag tone={s.crashed ? "danger" : "neutral"} className={cn(!s.crashed && "text-text-2")}>
                        {st(`sessions.end.${s.end_reason ?? "exit"}`)}
                      </Tag>
                    )}
                  </div>
                </li>
              );
            })}
      </ol>
    </Panel>
  );
}
