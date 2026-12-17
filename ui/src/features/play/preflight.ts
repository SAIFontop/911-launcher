import { PREFLIGHT_STEPS, type PreflightEvent, type PreflightStepId, type StepStatus } from "@/lib/models";

/** PLAY button states (DESIGN.md §10 PlayButton). */
export type PlayPhase = "ready" | "checking" | "applying" | "launching" | "running";

/** Which button phase each SYSTEM.md 1.5 step belongs to. */
export const STEP_PHASE: Record<PreflightStepId, Exclude<PlayPhase, "ready" | "running">> = {
  game: "checking",
  server: "checking",
  build: "checking",
  mods: "checking",
  profile: "applying",
  cache: "applying",
  performance: "applying",
  launch: "launching",
  monitor: "launching",
};

export interface PreflightState {
  phase: PlayPhase;
  steps: Record<PreflightStepId, StepStatus>;
  current: PreflightStepId | null;
  startedAt: number | null;
  gameStartedAt: number | null;
  error: { step: PreflightStepId; reason: string } | null;
  /** FiveM already runs: waiting for the user to confirm joining from it. */
  confirm: "game_running" | null;
}

export type PreflightAction =
  | { type: "start"; at: number }
  | { type: "event"; event: PreflightEvent; at: number }
  | { type: "cancel" }
  /** The user confirmed joining from the running game: the pipeline runs again. */
  | { type: "confirmed" }
  | { type: "reset" };

const pendingSteps = () =>
  Object.fromEntries(PREFLIGHT_STEPS.map((s) => [s, "pending" as StepStatus])) as Record<PreflightStepId, StepStatus>;

export const initialPreflight = (): PreflightState => ({
  phase: "ready",
  steps: pendingSteps(),
  current: null,
  startedAt: null,
  gameStartedAt: null,
  error: null,
  confirm: null,
});

const DONE: StepStatus[] = ["ok", "warn", "skipped"];
export const isStepDone = (s: StepStatus) => DONE.includes(s);

export function preflightReducer(state: PreflightState, action: PreflightAction): PreflightState {
  switch (action.type) {
    case "start":
      if (state.phase !== "ready") return state;
      return { ...initialPreflight(), phase: "checking", startedAt: action.at };

    case "cancel":
      if (state.phase === "ready" || state.phase === "running") return state;
      return initialPreflight();

    case "reset":
      return initialPreflight();

    case "confirmed":
      if (!state.confirm) return state;
      return { ...initialPreflight(), phase: "checking", startedAt: state.startedAt };

    case "event": {
      const e = action.event;
      if (state.phase === "ready") return state; // stale event from a cancelled run
      switch (e.type) {
        case "step": {
          if (state.phase === "running" || state.confirm) return state;
          const steps = { ...state.steps, [e.step]: e.status };
          const phase = e.status === "running" ? STEP_PHASE[e.step] : state.phase;
          return { ...state, steps, phase, current: e.step };
        }
        case "failed":
          return {
            ...initialPreflight(),
            steps: { ...state.steps, [e.step]: "failed" },
            error: { step: e.step, reason: e.reason },
          };
        case "confirm":
          return { ...state, confirm: e.reason, current: "game", steps: { ...state.steps, game: "warn" } };
        case "game-started":
          return { ...state, phase: "running", current: null, gameStartedAt: action.at };
        case "game-exited":
          return initialPreflight();
      }
    }
  }
}

/** 0…1 progress across the nine steps; a running step counts as half. */
export function preflightProgress(state: PreflightState): number {
  if (state.phase === "running") return 1;
  if (state.phase === "ready") return 0;
  let done = 0;
  for (const s of PREFLIGHT_STEPS) {
    const st = state.steps[s];
    if (isStepDone(st)) done += 1;
    else if (st === "running") done += 0.5;
  }
  return done / PREFLIGHT_STEPS.length;
}

export const isBusy = (phase: PlayPhase) => phase === "checking" || phase === "applying" || phase === "launching";
