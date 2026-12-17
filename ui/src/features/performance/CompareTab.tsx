import { ArrowRight, Timer } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { Chart, cn, EmptyState, Panel, SectionLabel, StatusPill, Tag, type ChartSeries } from "@/design";
import { perfApi } from "./api";
import { showError, useLive } from "./hooks";
import { usePerfT } from "./i18n";
import type { BenchmarkReport, BenchmarkRow } from "./ipc.gen";
import { Metric } from "./Metric";
import { fmt, signedPct } from "./stats";

const NO_DIFF = 3;

function Delta({ pct }: { pct: number | null | undefined }) {
  const text = signedPct(pct);
  if (text == null) return null;
  const tone = Math.abs(pct!) < NO_DIFF ? "text-text-2" : pct! > 0 ? "text-ok" : "text-danger";
  return <span className={cn("font-mono text-h2 tnum", tone)}>{`${text}%`}</span>;
}

function Row({ label, before, after, pct, digits = 0 }: { label: string; before: number | null | undefined; after: number | null | undefined; pct: number | null | undefined; digits?: number }) {
  return (
    <div className="grid grid-cols-[120px_1fr_24px_1fr_96px] items-end gap-4 border-b border-line py-4 last:border-b-0">
      <span className="pb-1.5 text-micro font-semibold tracking-[0.06em] text-text-2 uppercase">{label}</span>
      <Metric size="lg" tone="muted" label="" value={fmt(before, digits)} />
      <ArrowRight className="mb-2 size-5 text-text-3 rtl:rotate-180" strokeWidth={1.75} />
      <Metric size="hero" label="" value={fmt(after, digits)} />
      <span className="pb-1.5 text-end">
        <Delta pct={pct} />
      </span>
    </div>
  );
}

export function CompareTab() {
  const { tp, lang } = usePerfT();
  const lastBenchmark = useLive((s) => s.lastBenchmark);
  const bench = useLive((s) => s.bench);
  const [runs, setRuns] = useState<BenchmarkRow[] | null>(null);
  const [selected, setSelected] = useState<number | null>(null);
  const [report, setReport] = useState<BenchmarkReport | null>(null);
  const [scene, setScene] = useState("");

  useEffect(() => {
    perfApi()
      .benchmarks(12)
      .then((r) => {
        setRuns(r);
        setSelected((cur) => lastBenchmark ?? cur ?? r[0]?.id ?? null);
      })
      .catch(showError);
    perfApi()
      .settings()
      .then((s) => setScene(s.benchmark_scene ?? ""))
      .catch(() => {});
  }, [lastBenchmark]);

  useEffect(() => {
    if (selected == null) return;
    perfApi().benchmarkResult(selected).then(setReport).catch(showError);
  }, [selected]);

  const chart = useMemo(() => {
    if (!report) return null;
    const after = report.benchmark.samples.fps;
    const before = report.baseline?.samples.fps ?? [];
    const n = Math.max(after.length, before.length);
    const xs = Array.from({ length: n }, (_, i) => i);
    const pad = (a: (number | null)[]) => xs.map((i) => a[i] ?? null);
    return report.baseline ? [xs, pad(before), pad(after)] : [xs, pad(after)];
  }, [report]);
  const series = useMemo<ChartSeries[]>(
    () => (report?.baseline ? [{ label: tp("bench.before"), tone: "blue" }, { label: tp("bench.after"), tone: "accent", fill: true }] : [{ label: tp("bench.after"), tone: "accent", fill: true }]),
    [report?.baseline, tp],
  );

  const time = (at: number) => new Date(at).toLocaleString(lang, { hour: "2-digit", minute: "2-digit", day: "numeric", month: "short" });

  if (runs && runs.length === 0 && !bench) {
    return (
      <Panel className="flex min-h-[420px] items-center justify-center">
        <EmptyState icon={<Timer />} title={tp("bench.emptyTitle")} line={tp("bench.emptyLine", { scene })} />
      </Panel>
    );
  }

  const c = report?.comparison;
  const b = report?.benchmark;
  const base = report?.baseline;
  const verdictTone = !c ? "neutral" : !c.fair ? "warn" : c.verdict === "better" ? "ok" : c.verdict === "worse" ? "danger" : "neutral";

  return (
    <div className="flex gap-4">
      <Panel className="flex min-w-0 flex-1 flex-col px-6 pt-5 pb-4">
        {bench && (
          <div className="mb-4 flex flex-col gap-2" data-bench-running>
            <div className="flex items-center justify-between text-small">
              <span className="text-text">{tp("bench.running", { label: bench.label })}</span>
              <span className="font-mono text-text-2 tnum">{tp("bench.progress", { elapsed: bench.elapsed_s, total: bench.total_s })}</span>
            </div>
            <div className="h-1 overflow-hidden rounded-full bg-hover">
              <div className="h-full rounded-full bg-accent shadow-[0_0_12px_var(--color-accent-glow)]" style={{ width: `${(bench.elapsed_s / bench.total_s) * 100}%` }} />
            </div>
          </div>
        )}
        <div className="flex items-center gap-3">
          <StatusPill tone={verdictTone}>
            {c ? (c.fair ? tp(`bench.verdict.${c.verdict}`) : tp("bench.unfair")) : tp("bench.noBaseline")}
          </StatusPill>
          {c && !c.fair && c.reasons.map((r) => <Tag key={r} tone="warn">{tp(`bench.reason.${r}`)}</Tag>)}
          {c?.fair && c.verdict === "no_difference" && <span className="text-small text-text-3">{tp("bench.noDiffLine")}</span>}
          {!c && b && <span className="truncate text-small text-text-3">{tp("bench.noBaselineLine")}</span>}
        </div>
        {b && (
          <>
            <div className="mt-2 grid grid-cols-[120px_1fr_24px_1fr_96px] gap-4 pt-2 text-small text-text-3">
              <span />
              <span className="truncate">{base ? `${tp("bench.before")} · ${base.label}` : "—"}</span>
              <span />
              <span className="truncate text-text-2">{`${tp("bench.after")} · ${b.label}`}</span>
              <span />
            </div>
            <Row label={tp("metric.avgFps")} before={base?.avg_fps} after={b.avg_fps} pct={c?.avg_fps_pct} />
            <Row label={tp("metric.low1")} before={base?.low1} after={b.low1} pct={c?.low1_pct} />
            <Row label={tp("metric.low01")} before={base?.low01} after={b.low01} pct={c?.low01_pct} />
            <div className="mt-3 flex flex-col gap-2">
              <SectionLabel>{tp("bench.perSecond")}</SectionLabel>
              {chart && <Chart data={chart as never} series={series} height={132} />}
            </div>
          </>
        )}
      </Panel>

      <Panel className="flex w-[264px] shrink-0 flex-col gap-1 overflow-hidden px-2 py-3">
        <SectionLabel className="px-3 pb-2">{tp("bench.recent")}</SectionLabel>
        <div className="flex flex-col gap-0.5 overflow-y-auto">
          {(runs ?? []).map((r) => (
            <button
              key={r.id}
              type="button"
              onClick={() => setSelected(r.id)}
              className={cn(
                "flex cursor-pointer flex-col gap-0.5 rounded-md px-3 py-2 text-start transition-colors duration-(--dur-fast) ease-launch hover:bg-hover",
                selected === r.id && "bg-press",
              )}
            >
              <span className="flex items-center justify-between gap-2">
                <span className="truncate text-body text-text">{r.label}</span>
                <span className="font-mono text-body text-text tnum">{fmt(r.avg_fps)}</span>
              </span>
              <span className="flex items-center justify-between gap-2 text-small text-text-3">
                <span className="truncate">{`${r.samples.scene} · ${time(r.at)}`}</span>
                <span className="shrink-0 font-mono whitespace-nowrap tnum">{`${tp("metric.low1")} ${fmt(r.low1)}`}</span>
              </span>
            </button>
          ))}
        </div>
      </Panel>
    </div>
  );
}
