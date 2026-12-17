import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { PREFLIGHT_STEPS, type PreflightEvent } from "@/lib/models";
import { runMockPreflight, MOCK_STEP_MS } from "@/lib/mock/preflight";
import { mockReadiness } from "@/lib/mock/misc";
import { MOCK_SERVERS } from "@/lib/mock/servers";
import {
  initialPreflight,
  isBusy,
  preflightProgress,
  preflightReducer,
  STEP_PHASE,
  type PreflightState,
} from "./preflight";
import { lineStatus, panelTone } from "./readiness";

const ev = (event: PreflightEvent, at = 1) => ({ type: "event" as const, event, at });

function runAll(events: PreflightEvent[], from = preflightReducer(initialPreflight(), { type: "start", at: 0 })): PreflightState {
  return events.reduce((s, e) => preflightReducer(s, ev(e)), from);
}

describe("preflight reducer", () => {
  it("starts in ready with every step pending", () => {
    const s = initialPreflight();
    expect(s.phase).toBe("ready");
    expect(Object.values(s.steps).every((v) => v === "pending")).toBe(true);
    expect(preflightProgress(s)).toBe(0);
  });

  it("start moves to checking only from ready", () => {
    const s = preflightReducer(initialPreflight(), { type: "start", at: 5 });
    expect(s.phase).toBe("checking");
    expect(s.startedAt).toBe(5);
    expect(preflightReducer(s, { type: "start", at: 9 })).toBe(s);
  });

  it("maps SYSTEM.md 1.5 steps to button phases in order", () => {
    expect(PREFLIGHT_STEPS.map((s) => STEP_PHASE[s])).toEqual([
      "checking",
      "checking",
      "checking",
      "checking",
      "applying",
      "applying",
      "applying",
      "launching",
      "launching",
    ]);
  });

  it("walks ready → checking → applying → launching → running → ready", () => {
    const phases: string[] = [];
    let s = preflightReducer(initialPreflight(), { type: "start", at: 0 });
    phases.push(s.phase);
    for (const step of PREFLIGHT_STEPS) {
      s = preflightReducer(s, ev({ type: "step", step, status: "running" }));
      phases.push(s.phase);
      s = preflightReducer(s, ev({ type: "step", step, status: "ok" }));
    }
    expect(preflightProgress(s)).toBe(1);
    s = preflightReducer(s, ev({ type: "game-started" }, 100));
    expect(s.phase).toBe("running");
    expect(s.gameStartedAt).toBe(100);
    s = preflightReducer(s, ev({ type: "game-exited" }));
    expect(s.phase).toBe("ready");
    expect([...new Set(phases)]).toEqual(["checking", "applying", "launching"]);
  });

  it("progress counts a running step as half and only grows", () => {
    let s = preflightReducer(initialPreflight(), { type: "start", at: 0 });
    let last = 0;
    for (const step of PREFLIGHT_STEPS) {
      s = preflightReducer(s, ev({ type: "step", step, status: "running" }));
      const mid = preflightProgress(s);
      expect(mid).toBeGreaterThan(last);
      s = preflightReducer(s, ev({ type: "step", step, status: step === "cache" ? "skipped" : "ok" }));
      const done = preflightProgress(s);
      expect(done).toBeGreaterThan(mid);
      last = done;
    }
    expect(last).toBe(1);
  });

  it("a failed step returns to ready and keeps the error", () => {
    const s = runAll([
      { type: "step", step: "game", status: "running" },
      { type: "step", step: "game", status: "ok" },
      { type: "step", step: "server", status: "running" },
      { type: "failed", step: "server", reason: "timeout" },
    ]);
    expect(s.phase).toBe("ready");
    expect(s.error).toEqual({ step: "server", reason: "timeout" });
    expect(s.steps.server).toBe("failed");
  });

  it("cancel during preflight resets; cancel while running is ignored", () => {
    const busy = runAll([{ type: "step", step: "mods", status: "running" }]);
    expect(preflightReducer(busy, { type: "cancel" }).phase).toBe("ready");
    const running = runAll([{ type: "game-started" }]);
    expect(preflightReducer(running, { type: "cancel" })).toBe(running);
  });

  it("game already running: waits for confirmation, then runs again", () => {
    const asked = runAll([
      { type: "step", step: "game", status: "running" },
      { type: "step", step: "game", status: "failed" },
      { type: "confirm", reason: "game_running" },
    ]);
    expect(asked.confirm).toBe("game_running");
    expect(asked.steps.game).toBe("warn");
    expect(isBusy(asked.phase)).toBe(true);
    // Late events of the first run are ignored while the question is open.
    expect(preflightReducer(asked, ev({ type: "step", step: "server", status: "running" }))).toBe(asked);
    const again = preflightReducer(asked, { type: "confirmed" });
    expect(again.confirm).toBeNull();
    expect(again.phase).toBe("checking");
    expect(again.steps.game).toBe("pending");
    expect(runAll([{ type: "step", step: "game", status: "warn" }, { type: "game-started" }], again).phase).toBe("running");
    // Declining = cancel.
    expect(preflightReducer(asked, { type: "cancel" }).phase).toBe("ready");
    // `confirmed` without a question does nothing.
    const busy = runAll([{ type: "step", step: "mods", status: "running" }]);
    expect(preflightReducer(busy, { type: "confirmed" })).toBe(busy);
  });

  it("unknown readiness lines stay dim and never count as notes", () => {
    const item = { id: "mods" as const, status: "unknown" as const, params: {}, reason: "noSource" as const };
    expect(lineStatus(item, "ready", initialPreflight().steps)).toBe("pending");
    expect(panelTone([item], "ready")).toBe("ok");
  });

  it("ignores stale events after a cancel", () => {
    const s = initialPreflight();
    expect(preflightReducer(s, ev({ type: "step", step: "launch", status: "running" }))).toBe(s);
    expect(preflightReducer(s, ev({ type: "game-started" }))).toBe(s);
  });

  it("isBusy covers only the three progress phases", () => {
    expect(["ready", "checking", "applying", "launching", "running"].map((p) => isBusy(p as never))).toEqual([
      false,
      true,
      true,
      true,
      false,
    ]);
  });
});

describe("mock preflight run", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  const readiness = mockReadiness(MOCK_SERVERS[0], undefined);
  const total = Object.values(MOCK_STEP_MS).reduce((a, b) => a + b, 0) + 200;

  it("emits every step in order, then game-started; exit returns to ready", () => {
    const events: PreflightEvent[] = [];
    let state = preflightReducer(initialPreflight(), { type: "start", at: 0 });
    const run = runMockPreflight(readiness, (e) => {
      events.push(e);
      state = preflightReducer(state, ev(e));
    });
    vi.advanceTimersByTime(total);
    const running = events.filter((e) => e.type === "step" && e.status === "running").map((e) => (e as { step: string }).step);
    expect(running).toEqual([...PREFLIGHT_STEPS]);
    expect(events.at(-1)).toEqual({ type: "game-started" });
    expect(state.phase).toBe("running");
    run.exitGame();
    expect(state.phase).toBe("ready");
  });

  it("cancel stops all further events", () => {
    const events: PreflightEvent[] = [];
    const run = runMockPreflight(readiness, (e) => events.push(e));
    vi.advanceTimersByTime(MOCK_STEP_MS.game + 10);
    const n = events.length;
    run.cancel();
    vi.advanceTimersByTime(total);
    expect(events.length).toBe(n);
  });

  it("failAt stops at that step with a failed event", () => {
    const events: PreflightEvent[] = [];
    runMockPreflight(readiness, (e) => events.push(e), { failAt: "launch" });
    vi.advanceTimersByTime(total);
    expect(events.at(-1)).toEqual({ type: "failed", step: "launch", reason: "mock" });
    expect(events.some((e) => e.type === "game-started")).toBe(false);
  });
});

describe("READY panel mapping", () => {
  const items = mockReadiness(MOCK_SERVERS[2], undefined);

  it("shows readiness when idle and live step state while busy", () => {
    const build = items.find((i) => i.id === "build")!;
    const s = runAll([{ type: "step", step: "build", status: "running" }]);
    expect(lineStatus(build, "ready", s.steps)).toBe("ok");
    expect(lineStatus(build, "checking", s.steps)).toBe("checking");
    expect(lineStatus(items.find((i) => i.id === "vram")!, "checking", s.steps)).toBe("pending");
  });

  it("panel tone follows the worst item, busy while launching, ok in game", () => {
    expect(panelTone(items, "ready")).toBe("danger"); // Harbor Patrol has repeated crashes in the mock
    expect(panelTone(items, "applying")).toBe("busy");
    expect(panelTone(items, "running")).toBe("ok");
    expect(panelTone(undefined, "ready")).toBe("busy");
  });
});
