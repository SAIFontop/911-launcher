import { CalendarOff } from "lucide-react";
import { useMemo, useState } from "react";
import { Chart, Panel, SectionLabel, Skeleton, type ChartSeries } from "@/design";
import type { Period } from "./ipc.gen";
import { formatDate, formatDuration } from "./format";
import { useStatsT } from "./strings";

/** Hours per day or week, with a marker on buckets that had a crash. */
export function PlaytimePanel({ period, loading }: { period: Period | undefined; loading: boolean }) {
  const { st, tr, lang } = useStatsT();
  const [hover, setHover] = useState<number | null>(null);
  const points = useMemo(() => period?.points ?? [], [period]);
  const week = period?.bucket === "week";
  const labels = useMemo(
    () => points.map((p) => formatDate(p.start, lang, week ? { day: "numeric", month: "short" } : points.length > 14 ? { day: "numeric", month: "short" } : { weekday: "short", day: "numeric" })),
    [points, lang, week],
  );
  const values = useMemo(() => {
    const hours = points.map((p) => p.play_s / 3600);
    return [hours, points.map((p, i) => (p.crashes > 0 ? hours[i] : null))];
  }, [points]);
  const series = useMemo<ChartSeries[]>(
    () => [
      { label: st("chart.playTime"), kind: "bars", tone: "blue" },
      { label: st("chart.crashDay"), kind: "markers", tone: "danger" },
    ],
    [st],
  );
  const total = points.reduce((n, p) => n + p.play_s, 0);
  const h = hover != null ? points[hover] : null;

  return (
    <Panel className="flex h-[292px] min-w-0 flex-col" data-testid="stats-playtime">
      <div className="flex h-12 shrink-0 items-center gap-3 px-5">
        <SectionLabel className="flex-1">{st("chart.playTime")}</SectionLabel>
        <span className="truncate text-small text-text-2 tnum">
          {h
            ? st("chart.readout", { date: formatDate(h.start, lang, { weekday: "short", day: "numeric", month: "short" }), time: formatDuration(h.play_s, tr) })
            : week
              ? st("chart.perWeek")
              : st("chart.perDay")}
        </span>
        {h && h.crashes > 0 && <span className="text-small text-siren-red">{st("chart.crashDay")}</span>}
      </div>
      <div className="min-h-0 flex-1 px-3 pb-3">
        {loading && !period ? (
          <Skeleton className="mx-2 h-[220px]" />
        ) : total === 0 ? (
          <div className="flex h-full flex-col items-center justify-center gap-2 text-text-3">
            <CalendarOff size={20} strokeWidth={1.75} />
            <span className="text-small">{st("chart.empty")}</span>
          </div>
        ) : (
          <Chart labels={labels} values={values} series={series} height={224} yFormat={(v) => `${Math.round(v * 10) / 10}${tr("hero.hUnit")}`} onHover={setHover} />
        )}
      </div>
    </Panel>
  );
}
