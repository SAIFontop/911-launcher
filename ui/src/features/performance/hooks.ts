import { useEffect, useState } from "react";
import { create } from "zustand";
import { toast } from "@/design";
import { errorCode, perfApi } from "./api";
import { tpx } from "./i18n";
import type { BenchmarkEvent, CaptureState, LiveSample } from "./ipc.gen";

const HISTORY_S = 120;

interface LiveStore {
  history: LiveSample[];
  running: boolean;
  gameRunning: boolean;
  capture: CaptureState;
  bench: Extract<BenchmarkEvent, { state: "running" }> | null;
  /** Last finished benchmark id (to open its comparison). */
  lastBenchmark: number | null;
  attached: boolean;
  attach(): void;
}

/**
 * Live samples outlive the page: the store attaches once and keeps the last two minutes, so
 * switching sections doesn't blank the chart.
 */
export const useLive = create<LiveStore>()((set, get) => ({
  history: [],
  running: false,
  gameRunning: false,
  capture: { capturing: false },
  bench: null,
  lastBenchmark: null,
  attached: false,
  attach() {
    if (get().attached) return;
    set({ attached: true });
    const api = perfApi();
    void api.liveState().then((s) =>
      set({ history: s.history.slice(-HISTORY_S), running: s.running, gameRunning: s.game_running, capture: s.capture }),
    );
    void api.onSample((s) =>
      set((st) => ({
        history: [...st.history, s].slice(-HISTORY_S),
        running: true,
        capture: { ...st.capture, capturing: s.capturing },
      })),
    );
    void api.onBenchmark((e) => {
      if (e.state === "running") set({ bench: e });
      else if (e.state === "done") {
        set({ bench: null, lastBenchmark: e.id });
      } else {
        set({ bench: null });
        toast({ tone: "warn", title: tpx("bench.failed", { message: e.message }) });
      }
    });
  },
}));

/** Refreshes the capture state every few seconds (UAC result, game start/exit). */
export function useCaptureRefresh() {
  useEffect(() => {
    const api = perfApi();
    const tick = () =>
      void api
        .liveState()
        .then((s) => useLive.setState({ running: s.running, gameRunning: s.game_running, capture: s.capture }))
        .catch(() => {});
    const id = setInterval(tick, 4000);
    return () => clearInterval(id);
  }, []);
}

/** Toast for a rejected command. */
export function showError(e: unknown) {
  const { code, detail } = errorCode(e);
  const key = `errors.${code.replace(/\./g, "_")}`;
  toast({ tone: "danger", title: tpx(key, { defaultValue: tpx("errors.unknown") }), description: detail ?? undefined });
}

/** Small async-resource hook with a reload function. */
export function useResource<T>(load: () => Promise<T>, deps: unknown[] = []) {
  const [data, setData] = useState<T | null>(null);
  const [version, setVersion] = useState(0);
  useEffect(() => {
    let alive = true;
    load()
      .then((d) => alive && setData(d))
      .catch(showError);
    return () => {
      alive = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [version, ...deps]);
  return { data, setData, reload: () => setVersion((v) => v + 1) };
}
