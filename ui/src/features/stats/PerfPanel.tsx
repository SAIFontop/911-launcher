import { Gauge } from "lucide-react";
import { useMemo, useState } from "react";
import { Chart, Panel, SectionLabel, Skeleton, type ChartSeries } from "@/design";
import type { PerfPoint } from "./ipc.gen";
import { formatDate } from "./format";
import { useStatsT } from "./strings";

/** Average FPS and 1% low of every session, oldest first; average ping in the legend. */
export function PerfPanel({ points, loading }: { points: PerfPoint[] | undefined; loading: boolean }) {
  const { st, lang } = useStatsT();
  const [hover, setHover] = useState<number | null>(null);
  const data = useMemo(() => (points ?? []).filter((p) => p.avg_fps != null), [points]);
  const labels = useMemo(() => data.map((p) => formatDate(p.at, lang)), [data, lang]);
  const values = useMemo(() => [data.map((p) => p.avg_fps ?? null), data.map((p) => p.low1 ?? null)], [data]);
  const series = useMemo<ChartSeries[]>(
    () => [
      { label: st("perf.fps"), kind: "line", tone: "accent", fill: true },
      { label: st("perf.low1"), kind: "line", tone: "blue" },
    ],
    [st],
  );
  // Ping is on another scale than FPS: it is a number in the legend, not a third line.
  const pings = data.map((p) => p.avg_ping).filter((p): p is number => p != null);
  const avgPing = pings.length ? pings.reduce((a, b) => a + b, 0) / pings.length : null;
  const h = hover != null ? data[hover] : null;
  const ping = h ? h.avg_ping : avgPing;
  return (
    <Panel className="flex h-[268px] min-w-0 flex-col" data-testid="stats-perf">
      <div className="flex h-12 shrink-0 items-center gap-4 px-5">
        <SectionLabel className="flex-1">{st("perf.title")}</SectionLabel>
        <Legend tone="bg-accent" label={st("perf.fps")} value={h?.avg_fps} />
        <Legend tone="bg-siren-blue" label={st("perf.low1")} value={h?.low1} />
        {ping != null && (
          <span className="inline-flex items-center gap-1.5 text-small text-text-2" data-testid="stats-perf-ping">
            {st("perf.ping")}
            <span className="text-text tnum">{st("perf.ms", { ms: Math.round(ping) })}</span>
          </span>
        )}
      </div>
      <div className="min-h-0 flex-1 px-3 pb-3">
        {loading && !points ? (
          <Skeleton className="mx-2 h-[196px]" />
        ) : data.length < 2 ? (
          <div className="flex h-full flex-col items-center justify-center gap-2 px-8 text-center text-text-3">
            <Gauge size={20} strokeWidth={1.75} />
            <span className="text-small text-text-2">{st("perf.empty")}</span>
            <span className="text-small">{st("perf.hint")}</span>
          </div>
        ) : (
          <Chart labels={labels} values={values} series={series} height={200} onHover={setHover} />
        )}
      </div>
    </Panel>
  );
}

function Legend({ tone, label, value }: { tone: string; label: string; value: number | null | undefined }) {
  return (
    <span className="inline-flex items-center gap-1.5 text-small text-text-2">
      <span className={`size-2 rounded-full ${tone}`} />
      {label}
      {value != null && <span className="font-mono text-text tnum">{Math.round(value)}</span>}
    </span>
  );
}
