import { Pause, Play } from "lucide-react";
import { useMemo } from "react";
import { Chart, IconButton, Kbd, LiveDot, Panel, SectionLabel, type ChartSeries } from "@/design";
import { perfApi } from "./api";
import { showError, useLive } from "./hooks";
import { usePerfT } from "./i18n";
import type { GpuInfo, PerfSettings } from "./ipc.gen";
import { Meter, Metric } from "./Metric";
import { fmt, frametimeSeries } from "./stats";

const CHART_S = 30;

export function LiveTab({ gpu, settings }: { gpu: GpuInfo | null; settings: PerfSettings | null }) {
  const { tp } = usePerfT();
  const { history, running, gameRunning, capture } = useLive();
  const last = history.at(-1);
  const lastFrames = [...history].reverse().find((s) => s.fps != null) ?? null;
  const data = useMemo(() => frametimeSeries(history, CHART_S), [history]);
  const series = useMemo<ChartSeries[]>(() => [{ label: tp("metric.frametime"), tone: "accent", fill: true }], [tp]);
  const s = last?.sensors;
  const vramPct = s?.vram_used_mb && s.vram_total_mb ? (s.vram_used_mb / s.vram_total_mb) * 100 : null;
  const ramPct = s?.ram_used_mb && s.ram_total_mb ? (s.ram_used_mb / s.ram_total_mb) * 100 : null;

  const status = capture.error
    ? { tone: "danger" as const, text: tp("capture.error", { message: capture.error }) }
    : !running
      ? { tone: "neutral" as const, text: tp("live.stopped") }
      : capture.capturing && capture.process_name
        ? { tone: "ok" as const, text: tp("live.capturing", { process: capture.process_name }) }
        : { tone: "warn" as const, text: gameRunning ? tp("capture.uac") : tp("live.waitingGame") };

  const toggleLive = () => {
    const api = perfApi();
    (running ? api.liveStop() : api.liveStart())
      .then((st) => useLive.setState({ running: st.running, capture: st.capture, gameRunning: st.game_running }))
      .catch(showError);
  };

  return (
    <div className="flex flex-col gap-4">
      <Panel className="flex items-end gap-10 px-6 py-5">
        <Metric
          size="hero"
          tone="accent"
          label={tp("metric.fps")}
          value={fmt(lastFrames?.fps)}
          sub={
            <span className="flex items-center gap-2">
              <LiveDot tone={status.tone} pulse={status.tone === "ok"} />
              <span className="truncate" data-capture-status>
                {status.text}
              </span>
            </span>
          }
          className="min-w-[260px] flex-1"
        />
        <Metric label={tp("metric.low1")} value={fmt(lastFrames?.low1)} unit={tp("unit.fps")} />
        <Metric label={tp("metric.low01")} value={fmt(lastFrames?.low01)} unit={tp("unit.fps")} />
        <Metric label={tp("metric.frametime")} value={fmt(lastFrames?.frametime_ms, 1)} unit={tp("unit.ms")} />
        <Metric label={tp("metric.p99")} value={fmt(lastFrames?.frametime_p99_ms, 1)} unit={tp("unit.ms")} />
        <IconButton label={running ? tp("actions.liveStop") : tp("actions.liveStart")} onClick={toggleLive}>
          {running ? <Pause /> : <Play />}
        </IconButton>
      </Panel>

      <div className="flex gap-4">
        <Panel className="flex min-w-0 flex-1 flex-col gap-3 px-5 pt-4 pb-3">
          <div className="flex items-baseline justify-between gap-4">
            <SectionLabel>{tp("live.chartTitle")}</SectionLabel>
            <span className="truncate text-small text-text-3">{tp("live.chartLine", { seconds: CHART_S })}</span>
          </div>
          {data[0].length > 1 ? (
            <Chart data={data} series={series} height={248} unit={tp("unit.ms")} />
          ) : (
            <div className="flex h-[248px] items-center justify-center text-small text-text-3">{tp("live.noFrames")}</div>
          )}
        </Panel>

        <Panel className="flex w-[264px] shrink-0 flex-col gap-4 px-5 py-4">
          <SectionLabel>{tp("live.sensors")}</SectionLabel>
          <div className="grid grid-cols-2 gap-x-4 gap-y-3">
            <Metric size="md" label={tp("metric.gpuTemp")} value={fmt(s?.gpu_temp)} unit={tp("unit.c")} />
            <Metric size="md" label={tp("metric.cpuTemp")} value={fmt(s?.cpu_temp)} unit={tp("unit.c")} />
            <Metric size="md" label={tp("metric.power")} value={fmt(s?.gpu_power_w)} unit={tp("unit.w")} />
            <Metric size="md" label={tp("metric.cpu")} value={fmt(s?.cpu_util)} unit={tp("unit.pct")} />
          </div>
          <div className="flex flex-col gap-1.5">
            <Metric size="sm" label={tp("metric.vram")} value={`${fmt(s?.vram_used_mb)} / ${fmt(s?.vram_total_mb ?? gpu?.vram_total_mb)}`} unit={tp("unit.mb")} />
            <Meter pct={vramPct} />
          </div>
          <div className="flex flex-col gap-1.5">
            <Metric size="sm" label={tp("metric.ram")} value={`${fmt(s?.ram_used_mb)} / ${fmt(s?.ram_total_mb ?? gpu?.ram_total_mb)}`} unit={tp("unit.mb")} />
            <Meter pct={ramPct} />
          </div>
          <span className="truncate text-small text-text-3">{gpu ? `${gpu.name}${gpu.driver ? ` · ${gpu.driver}` : ""}` : ""}</span>
        </Panel>
      </div>

      <div className="flex items-center gap-6 px-1 text-small text-text-3">
        <span className="flex items-center gap-2">
          {tp("live.hotkeyOverlay")}
          <Kbd>{settings?.hotkey_overlay ?? ""}</Kbd>
        </span>
        <span className="flex items-center gap-2">
          {tp("live.hotkeyBenchmark")}
          <Kbd>{settings?.hotkey_benchmark ?? ""}</Kbd>
        </span>
        <span className="ms-auto truncate">{tp("live.overlayLimit")}</span>
      </div>
    </div>
  );
}
