import {
  PREFLIGHT_STEPS,
  type PreflightEvent,
  type PreflightStepId,
  type ReadinessItem,
  type StepStatus,
} from "../models";

/** Mock duration per step (ms). Mirrors the relative cost of SYSTEM.md 1.5 steps. */
export const MOCK_STEP_MS: Record<PreflightStepId, number> = {
  game: 350,
  server: 650,
  build: 700,
  mods: 850,
  profile: 900,
  cache: 600,
  performance: 650,
  launch: 900,
  monitor: 1300,
};

/** The outcome each step reports, derived from the readiness checks. */
export function mockStepOutcome(step: PreflightStepId, readiness: ReadinessItem[]): StepStatus {
  const find = (id: ReadinessItem["id"]) => readiness.find((r) => r.id === id)?.status ?? "ok";
  switch (step) {
    case "build":
      return find("build") === "ok" ? "ok" : "warn";
    case "mods":
      // Blocked mods are moved aside temporarily: the step succeeds with a warning.
      return find("mods") === "ok" ? "ok" : "warn";
    case "cache":
      return find("cache") === "ok" ? "skipped" : "ok";
    default:
      return "ok";
  }
}

export interface MockRun {
  cancel(): void;
  /** Mock-only: pretend the game process exited. */
  exitGame(): void;
}

/**
 * Plays the preflight pipeline with timers, emitting the same events the
 * real core publishes on `preflight://step` and through the GameWatcher.
 */
export function runMockPreflight(
  readiness: ReadinessItem[],
  emit: (e: PreflightEvent) => void,
  opts: { speed?: number; failAt?: PreflightStepId } = {},
): MockRun {
  const speed = opts.speed ?? 1;
  const timers: ReturnType<typeof setTimeout>[] = [];
  let at = 0;
  let stopped = false;
  let started = false;

  const schedule = (ms: number, fn: () => void) => {
    at += ms / speed;
    timers.push(
      setTimeout(() => {
        if (!stopped) fn();
      }, at),
    );
  };

  for (const step of PREFLIGHT_STEPS) {
    schedule(0, () => emit({ type: "step", step, status: "running" }));
    if (opts.failAt === step) {
      schedule(MOCK_STEP_MS[step], () => {
        emit({ type: "failed", step, reason: "mock" });
        stopped = true;
      });
      break;
    }
    schedule(MOCK_STEP_MS[step], () => emit({ type: "step", step, status: mockStepOutcome(step, readiness) }));
  }
  if (!opts.failAt) {
    schedule(120, () => {
      started = true;
      emit({ type: "game-started" });
    });
  }

  return {
    cancel() {
      stopped = true;
      timers.forEach(clearTimeout);
    },
    exitGame() {
      if (started && !stopped) {
        stopped = true;
        emit({ type: "game-exited" });
      }
    },
  };
}
