import { ArrowDownRight, ArrowUpRight } from "lucide-react";
import type { ReactNode } from "react";
import { Skeleton, Tooltip, cn } from "@/design";
import type { Streak, Summary } from "./ipc.gen";
import { deltaPct, durationParts, formatDate } from "./format";
import { useStatsT } from "./strings";

/** The few big numbers on top (DESIGN.md §9 Stats): play time leads, three quieter ones follow. */
export function Hero({ summary, loading }: { summary: Summary | undefined; loading: boolean }) {
  const { st, lang } = useStatsT();
  if (loading || !summary) return <HeroSkeleton />;
  const { h, m } = durationParts(summary.play_s);
  const playDelta = deltaPct(summary.play_s, summary.prev_play_s);
  const fpsDelta = deltaPct(summary.avg_fps, summary.prev_avg_fps);
  return (
    <section className="flex items-stretch gap-9 px-10 pt-7 pb-7" data-testid="stats-hero">
      <div className="flex min-w-0 shrink-0 flex-col gap-2">
        <Label>{st("hero.playTime")}</Label>
        <div className="flex items-baseline gap-1 font-medium tnum text-text [text-shadow:0_0_32px_var(--color-accent-glow)]">
          <span className="font-mono text-[64px] leading-none">{h}</span>
          <span className="me-3 text-h2 text-accent">{st("hero.hUnit")}</span>
          <span className="font-mono text-[64px] leading-none">{String(m).padStart(2, "0")}</span>
          <span className="text-h2 text-accent">{st("hero.mUnit")}</span>
        </div>
        {summary.range === "all" ? (
          <Sub>{summary.first_at != null ? st("hero.allTime", { date: formatDate(summary.first_at, lang, { day: "numeric", month: "short", year: "numeric" }) }) : st("hero.newPeriod")}</Sub>
        ) : (
          <Delta pct={playDelta} />
        )}
      </div>
      <Rule />
      <Stat label={st("hero.sessions")} value={summary.sessions} sub={st("hero.servers", { count: summary.servers })} />
      <Rule />
      <StreakStat streak={summary.streak} />
      <Rule />
      <Stat
        label={st("hero.fps")}
        value={summary.avg_fps != null ? Math.round(summary.avg_fps) : "—"}
        sub={
          summary.avg_fps == null ? (
            st("hero.noFps")
          ) : summary.range !== "all" && fpsDelta != null ? (
            <Delta pct={fpsDelta} compact />
          ) : summary.low1 != null ? (
            st("hero.low1", { fps: Math.round(summary.low1) })
          ) : null
        }
      />
    </section>
  );
}

function Label({ children }: { children: ReactNode }) {
  return <span className="text-micro font-semibold tracking-[0.06em] text-text-2 uppercase">{children}</span>;
}

function Sub({ children }: { children: ReactNode }) {
  return <span className="truncate text-small text-text-3">{children}</span>;
}

function Rule() {
  return <div aria-hidden className="w-px shrink-0 self-stretch bg-linear-to-b from-transparent via-line-strong to-transparent" />;
}

function Stat({ label, value, sub }: { label: ReactNode; value: ReactNode; sub?: ReactNode }) {
  return (
    <div className="flex min-w-0 flex-1 flex-col justify-end gap-2">
      <Label>{label}</Label>
      <span className="font-mono text-[40px] leading-none font-medium tnum text-text">{value}</span>
      <Sub>{sub}</Sub>
    </div>
  );
}

function Delta({ pct, compact }: { pct: number | null; compact?: boolean }) {
  const { st } = useStatsT();
  if (pct == null) return <Sub>{st("hero.newPeriod")}</Sub>;
  const up = pct >= 0;
  return (
    <span className={cn("inline-flex items-center gap-1 text-small", up ? "text-ok" : "text-text-2")}>
      {up ? <ArrowUpRight size={14} strokeWidth={2} /> : <ArrowDownRight size={14} strokeWidth={2} />}
      <span className="font-mono tnum">{`${up ? "+" : ""}${pct}%`}</span>
      {!compact && <span className="text-text-3">{st("hero.vsPrev")}</span>}
    </span>
  );
}

/** Sessions since the last crash, with a strip of the last sessions (red = crashed). */
function StreakStat({ streak }: { streak: Streak }) {
  const { st, lang } = useStatsT();
  return (
    <div className="flex min-w-0 flex-[1.3] flex-col justify-end gap-2" data-testid="stats-streak">
      <Label>{st("hero.streak")}</Label>
      <div className="flex items-baseline gap-2">
        <span className="font-mono text-[40px] leading-none font-medium tnum text-text">{streak.sessions}</span>
        <span className="text-small text-text-2">{st("hero.streakUnit", { count: streak.sessions })}</span>
      </div>
      <div className="flex items-center gap-3">
        {streak.recent.length > 0 && (
          <Tooltip content={st("hero.best", { n: streak.best })}>
            <div className="flex h-3 items-end gap-[3px]" aria-hidden>
              {streak.recent.map((crashed, i) => (
                <span
                  key={i}
                  className={cn(
                    "w-[4px] rounded-full",
                    crashed ? "h-3 bg-siren-red shadow-[0_0_8px_var(--color-siren-red-glow)]" : "h-2 bg-ok/55",
                  )}
                />
              ))}
            </div>
          </Tooltip>
        )}
        <Sub>
          {streak.last_crash_at != null ? st("hero.lastCrash", { date: formatDate(streak.last_crash_at, lang) }) : st("hero.noCrash")}
        </Sub>
      </div>
    </div>
  );
}

function HeroSkeleton() {
  return (
    <section className="flex items-end gap-9 px-10 pt-7 pb-7">
      <div className="flex flex-col gap-3">
        <Skeleton className="h-3 w-20" />
        <Skeleton className="h-16 w-64" />
        <Skeleton className="h-3 w-40" />
      </div>
      {[0, 1, 2].map((i) => (
        <div key={i} className="flex flex-1 flex-col gap-3">
          <Skeleton className="h-3 w-20" />
          <Skeleton className="h-10 w-24" />
          <Skeleton className="h-3 w-28" />
        </div>
      ))}
    </section>
  );
}
