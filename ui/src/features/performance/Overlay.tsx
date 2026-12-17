import { useEffect, useState } from "react";
import { cn } from "@/design";
import { perfApi } from "./api";
import { usePerfT } from "./i18n";
import type { LiveSample } from "./ipc.gen";
import { fmt } from "./stats";

function Cell({ label, value, unit, tone }: { label: string; value: string; unit?: string; tone?: string }) {
  return (
    <div className="flex flex-col">
      <span className="text-[10px] leading-3 font-semibold tracking-[0.06em] text-text-2 uppercase">{label}</span>
      <span className={cn("font-mono text-body font-medium text-text tnum", tone)}>
        {value}
        {unit && <span className="ms-0.5 text-[10px] text-text-3">{unit}</span>}
      </span>
    </div>
  );
}

/**
 * In-game overlay: FPS, 1 % low, temps, VRAM, RAM. Shown over Borderless/Windowed games only
 * (exclusive fullscreen owns the screen). Ping is not wired yet — see docs/requests/perf.md.
 */
export function Overlay() {
  const { tp } = usePerfT();
  const [s, setS] = useState<LiveSample | null>(null);
  useEffect(() => {
    const api = perfApi();
    void api.liveState().then((st) => setS(st.history.at(-1) ?? null));
    let un: (() => void) | undefined;
    void api.onSample(setS).then((u) => (un = u));
    return () => un?.();
  }, []);
  const fps = s?.fps;
  const fpsTone = fps == null ? "text-text-2" : fps >= 60 ? "text-ok" : fps >= 40 ? "text-warn" : "text-danger";
  const sn = s?.sensors;
  return (
    <div className="p-1" data-overlay>
      {/* No backdrop blur across windows: a near-opaque surface keeps it readable over any game frame. */}
      <div className="inline-flex flex-col gap-2 rounded-md border border-line-strong bg-bg-raised/92 px-3 py-2 shadow-glass">
        <div className="flex items-end gap-4">
          <div className="flex flex-col">
            <span className="text-[10px] leading-3 font-semibold tracking-[0.06em] text-text-2 uppercase">{tp("metric.fps")}</span>
            <span className={cn("font-mono text-h1 leading-none font-medium tnum", fpsTone)}>{fmt(fps)}</span>
          </div>
          <Cell label={tp("metric.low1")} value={fmt(s?.low1)} />
          <Cell label={tp("metric.frametime")} value={fmt(s?.frametime_ms, 1)} unit={tp("unit.ms")} />
        </div>
        <div className="flex gap-4">
          <Cell label={tp("metric.gpu")} value={fmt(sn?.gpu_temp)} unit={tp("unit.c")} />
          <Cell label={tp("metric.cpu")} value={fmt(sn?.cpu_temp)} unit={tp("unit.c")} />
          <Cell label={tp("metric.vram")} value={fmt(sn?.vram_used_mb)} unit={tp("unit.mb")} />
          <Cell label={tp("metric.ram")} value={fmt(sn?.ram_used_mb)} unit={tp("unit.mb")} />
          <Cell label={tp("metric.ping")} value="—" />
        </div>
      </div>
    </div>
  );
}
