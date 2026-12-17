import { Server } from "lucide-react";
import { Panel, SectionLabel, ServerArt, Skeleton, cn } from "@/design";
import { withAlpha } from "@/lib/format";
import type { ServerAgg } from "./ipc.gen";
import type { ServerArtInfo } from "./source";
import { formatDuration } from "./format";
import { useStatsT } from "./strings";

export const NO_SERVER_COLOR = "#5B6170";

/** Most played servers as banner strips, with their share of the play time. */
export function TopServers({ servers, art, loading }: { servers: ServerAgg[] | undefined; art: Map<string, ServerArtInfo>; loading: boolean }) {
  const { st, tr } = useStatsT();
  const top = (servers ?? []).filter((s) => s.server_key != null).slice(0, 4);
  return (
    <Panel className="flex h-[292px] min-w-0 flex-col" data-testid="stats-top-servers">
      <div className="flex h-12 shrink-0 items-center px-5">
        <SectionLabel>{st("servers.title")}</SectionLabel>
      </div>
      <ol className="flex min-h-0 flex-1 flex-col gap-2 px-3 pb-3">
        {loading && !servers ? (
          [0, 1, 2, 3].map((i) => <Skeleton key={i} className="h-[52px]" />)
        ) : top.length === 0 ? (
          <li className="flex flex-1 flex-col items-center justify-center gap-2 text-text-3">
            <Server size={20} strokeWidth={1.75} />
            <span className="text-small">{st("servers.empty")}</span>
          </li>
        ) : (
          top.map((s, i) => {
            const a = art.get(s.server_key!);
            const color = a?.color ?? NO_SERVER_COLOR;
            const name = s.server_name ?? a?.name ?? s.server_key!;
            return (
              <li
                key={s.server_key}
                className={cn("group relative isolate h-[52px] shrink-0 overflow-hidden rounded-md border border-line", i === 0 && "border-line-strong")}
                style={{ boxShadow: i === 0 ? `0 0 24px ${withAlpha(color, 0.18)}` : undefined }}
              >
                <div className="absolute inset-0 -z-20 opacity-90">
                  <ServerArt seed={s.server_key!} color={color} bannerUrl={a?.bannerUrl} compact />
                </div>
                <div className="absolute inset-0 -z-10 bg-linear-to-r from-bg/85 via-bg/50 to-transparent rtl:bg-linear-to-l" />
                <div className="flex h-full items-center gap-3 px-3">
                  <span className="w-6 shrink-0 font-display text-h2 font-bold text-text-3 tnum">{String(i + 1).padStart(2, "0")}</span>
                  <div className="flex min-w-0 flex-1 flex-col">
                    <span className="truncate text-body font-semibold text-text">{name}</span>
                    <span className="truncate text-small text-text-2">
                      {st("servers.sessions", { count: s.sessions })}
                      {s.avg_ping != null && <span className="tnum">{` · ${st("servers.ping", { ms: Math.round(s.avg_ping) })}`}</span>}
                    </span>
                  </div>
                  <div className="flex shrink-0 flex-col items-end">
                    <span className="text-body font-semibold text-text tnum">{formatDuration(s.play_s, tr)}</span>
                    <span className="font-mono text-small text-text-3 tnum">{`${Math.round((s.share ?? 0) * 100)}%`}</span>
                  </div>
                </div>
                <div className="absolute start-0 bottom-0 h-0.5 rounded-full" style={{ width: `${Math.max(2, (s.share ?? 0) * 100)}%`, background: color, boxShadow: `0 0 10px ${withAlpha(color, 0.6)}` }} />
              </li>
            );
          })
        )}
      </ol>
    </Panel>
  );
}
