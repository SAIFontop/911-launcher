import { useEffect, useRef } from "react";
import uPlot from "uplot";
import { cn } from "./cn";

export type ChartTone = "accent" | "blue" | "ok" | "warn" | "danger";

export interface ChartSeries {
  label: string;
  tone: ChartTone;
  /**
   * - `line` (default): a 2 px line; `fill` adds a gradient under it.
   * - `bars`: rounded bars, one per x value (counts, hours per day).
   * - `markers`: dots only, no line (events on a bar, e.g. crash days).
   */
  kind?: "line" | "bars" | "markers";
  /** Fill under the line. */
  fill?: boolean;
}

interface BaseProps {
  series: ChartSeries[];
  height?: number;
  className?: string;
  /** Suffix for the y axis ticks (ignored when `yFormat` is given). */
  unit?: string;
  /** Format for the y axis ticks. */
  yFormat?: (v: number) => string;
  /** Hovered x index (`null` when the cursor leaves). */
  onHover?: (i: number | null) => void;
}

/** Numeric x: uPlot's aligned data `[x[], y1[], y2[], …]`. */
interface NumericProps extends BaseProps {
  data: uPlot.AlignedData;
  labels?: undefined;
  values?: undefined;
}

/**
 * Categorical x (day / week buckets): `labels[i]` is shown under x = i; `values` has one array per
 * series aligned with `labels`. The y axis starts at 0.
 */
interface CategoricalProps extends BaseProps {
  labels: string[];
  values: (number | null)[][];
  data?: undefined;
}

type ChartProps = NumericProps | CategoricalProps;

const TONE_VAR: Record<ChartTone, [string, string]> = {
  accent: ["--color-accent", "#ff2d55"],
  blue: ["--color-siren-blue", "#2f7bff"],
  ok: ["--color-ok", "#2bd47d"],
  warn: ["--color-warn", "#ffb020"],
  danger: ["--color-siren-red", "#ff2d55"],
};

function cssVar(name: string, fallback: string): string {
  const v = typeof document === "undefined" ? "" : getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  return v && !v.startsWith("var(") ? v : fallback;
}

function hexToRgba(hex: string, a: number): string {
  const m = /^#([0-9a-f]{6})$/i.exec(hex);
  if (!m) return hex;
  const n = parseInt(m[1], 16);
  return `rgba(${(n >> 16) & 255},${(n >> 8) & 255},${n & 255},${a})`;
}

function gradient(c: string, top: number, bottom: number) {
  return (u: uPlot) => {
    const g = u.ctx.createLinearGradient(0, u.bbox.top, 0, u.bbox.top + u.bbox.height);
    g.addColorStop(0, hexToRgba(c, top));
    g.addColorStop(1, hexToRgba(c, bottom));
    return g;
  };
}

function seriesOpts(s: ChartSeries, bars: uPlot.Series.PathBuilder): uPlot.Series {
  const [v, fb] = TONE_VAR[s.tone];
  const c = cssVar(v, fb);
  switch (s.kind ?? "line") {
    case "bars":
      return { label: s.label, paths: bars, points: { show: false }, stroke: hexToRgba(c, 0.9), width: 0, fill: gradient(c, 0.95, 0.25) };
    case "markers":
      return { label: s.label, paths: () => null, stroke: c, width: 0, points: { show: true, size: 7, width: 0, fill: c, stroke: c } };
    case "line":
      return { label: s.label, stroke: c, width: 2, points: { show: false }, spanGaps: true, fill: s.fill ? gradient(c, 0.28, 0) : undefined };
  }
}

const clean = (v: (number | null)[]) => v.map((x) => (x == null || !Number.isFinite(x) ? null : x));

/** uPlot in system colours (DESIGN.md §10): lines, bars and markers over a numeric or labelled x axis. */
export function Chart(props: ChartProps) {
  const { series, height = 200, className, unit = "", yFormat, onHover } = props;
  const categorical = props.labels !== undefined;
  const ref = useRef<HTMLDivElement>(null);
  const plot = useRef<uPlot | null>(null);
  // Read through refs so a new closure (formatters, labels) does not rebuild the plot.
  const labelsRef = useRef(props.labels);
  labelsRef.current = props.labels;
  const fmtRef = useRef(yFormat);
  fmtRef.current = yFormat;
  const hoverRef = useRef(onHover);
  hoverRef.current = onHover;

  const aligned = (): uPlot.AlignedData =>
    props.labels !== undefined ? [props.labels.map((_, i) => i), ...props.values.map(clean)] : props.data;

  const shape = series.map((s) => `${s.kind ?? "line"}:${s.tone}:${s.fill ? 1 : 0}`).join(",");

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const text3 = cssVar("--color-text-3", "#5b6170");
    const line = cssVar("--color-line", "rgba(255,255,255,0.06)");
    const font = `11px ${cssVar("--font-mono", "monospace")}`;
    const axis: uPlot.Axis = { stroke: text3, grid: { stroke: line, width: 1 }, ticks: { show: false }, font, gap: 6 };
    const bars = uPlot.paths.bars!({ size: [0.62, 28], radius: 0.3 });
    const zeroBase = categorical || series.some((s) => s.kind === "bars");
    const yTick = (v: number) => (fmtRef.current ? fmtRef.current(v) : `${v}${unit}`);
    const opts: uPlot.Options = {
      width: el.clientWidth || 600,
      height,
      padding: categorical ? [14, 18, 0, 0] : [12, 8, 0, 0],
      legend: { show: false },
      cursor: { points: { size: 7 }, y: false, x: true, ...(categorical ? { drag: { x: false, y: false } } : {}) },
      scales: {
        x: categorical ? { time: false, range: (_u, min, max) => [min - 0.5, max + 0.5] } : { time: false },
        ...(zeroBase ? { y: { range: (_u: uPlot, _min: number, max: number): uPlot.Range.MinMax => [0, max > 0 ? max * 1.12 : 1] } } : {}),
      },
      axes: [
        categorical
          ? {
              ...axis,
              grid: { show: false },
              size: 28,
              space: 56,
              values: (_u, splits) => splits.map((i) => (Number.isInteger(i) ? (labelsRef.current?.[i] ?? "") : "")),
            }
          : { ...axis, values: (_u, v) => v.map((x) => `${x}`) },
        { ...axis, size: categorical ? 52 : 60, values: (_u, v) => v.map(yTick) },
      ],
      series: [{}, ...series.map((s) => seriesOpts(s, bars))],
      hooks: { setCursor: [(u) => hoverRef.current?.(u.cursor.idx ?? null)] },
    };
    plot.current = new uPlot(opts, aligned(), el);
    const ro = new ResizeObserver(() => plot.current?.setSize({ width: el.clientWidth, height }));
    ro.observe(el);
    const leave = () => hoverRef.current?.(null);
    el.addEventListener("mouseleave", leave);
    return () => {
      ro.disconnect();
      el.removeEventListener("mouseleave", leave);
      plot.current?.destroy();
      plot.current = null;
    };
    // Rebuild only when the series shape changes; data updates go through setData below.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [shape, height, unit, categorical]);

  useEffect(() => {
    plot.current?.setData(aligned());
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [props.data, props.labels, props.values]);

  // Charts read left to right in both languages (dates, numbers).
  return <div ref={ref} dir="ltr" className={cn("w-full [&_.u-select]:bg-siren-blue/10 [&_.u-cursor-x]:border-line-strong!", className)} />;
}
