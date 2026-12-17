import { PREFLIGHT_STEPS, type PreflightStepId, type StepStatus } from "../models";
import type { StepStatus as CoreStepStatus } from "../ipc/core.gen";

/**
 * Backend preflight step → the nine UI steps of SYSTEM.md 1.5.
 *
 * The backend runs any number of registered steps (`core.*`, `servers.status`, `perf.session_tweaks`,
 * later `mods.*`, `repair.*` …). Each has an `order` slot (`l911_core::preflight::order`): the slot
 * decides the UI step, so a section can add a step without a UI change. Ids are the fallback when the
 * order is unknown.
 */
const ORDER_SLOTS: [number, PreflightStepId][] = [
  [20, "game"], // < 20
  [30, "server"],
  [40, "build"],
  [50, "mods"],
  [60, "profile"],
  [70, "cache"],
  [80, "performance"],
  [90, "launch"],
];

const KNOWN_IDS: Record<string, PreflightStepId> = {
  "core.game_check": "game",
  "servers.status": "server",
  "core.build": "build",
  "core.launch": "launch",
  "core.follow": "monitor",
  "perf.session_tweaks": "performance",
};

export function uiStepFor(id: string, order?: number | null): PreflightStepId {
  if (typeof order === "number") {
    for (const [below, step] of ORDER_SLOTS) if (order < below) return step;
    return "monitor";
  }
  const known = KNOWN_IDS[id];
  if (known) return known;
  const section = id.split(".")[0];
  if (section === "mods") return id.includes("profile") ? "profile" : "mods";
  if (section === "repair") return "cache";
  if (section === "perf") return "performance";
  if (section === "servers") return "server";
  return "monitor";
}

/** Backend status → UI status. `rolled_back` only follows a failure or a cancel: not shown. */
export function uiStatus(s: CoreStepStatus): StepStatus | null {
  switch (s) {
    case "running":
      return "running";
    case "ok":
      return "ok";
    case "warning":
      return "warn";
    case "skipped":
      return "skipped";
    case "failed":
      return "failed";
    case "rolled_back":
      return null;
  }
}

const RANK: Record<StepStatus, number> = { pending: 0, skipped: 1, ok: 2, warn: 3, failed: 4, running: 5 };

/**
 * Folds backend step updates into UI step updates. Several backend steps can share one UI step
 * (the worst/most active one wins); UI steps nobody registered for are reported `skipped` as soon
 * as a later step starts, so the pipeline never shows a step waiting forever.
 */
export class StepAggregator {
  private readonly byUi = new Map<PreflightStepId, Map<string, StepStatus>>();
  private readonly shown = new Map<PreflightStepId, StepStatus>();

  constructor(private readonly orders: ReadonlyMap<string, number> = new Map()) {}

  /** Returns the UI updates to emit, in pipeline order. */
  push(id: string, status: CoreStepStatus): { step: PreflightStepId; status: StepStatus }[] {
    const st = uiStatus(status);
    if (st === null) return [];
    const ui = uiStepFor(id, this.orders.get(id));
    const out: { step: PreflightStepId; status: StepStatus }[] = [];
    const idx = PREFLIGHT_STEPS.indexOf(ui);
    for (const earlier of PREFLIGHT_STEPS.slice(0, idx)) {
      if (!this.shown.has(earlier)) out.push(...this.set(earlier, "skipped"));
    }
    const members = this.byUi.get(ui) ?? new Map<string, StepStatus>();
    members.set(id, st);
    this.byUi.set(ui, members);
    let agg: StepStatus = "pending";
    for (const m of members.values()) if (RANK[m] > RANK[agg]) agg = m;
    out.push(...this.set(ui, agg));
    return out;
  }

  /** At the end of a successful run: every UI step still untouched is `skipped`. */
  finish(): { step: PreflightStepId; status: StepStatus }[] {
    return PREFLIGHT_STEPS.filter((s) => !this.shown.has(s)).flatMap((s) => this.set(s, "skipped"));
  }

  private set(step: PreflightStepId, status: StepStatus) {
    if (this.shown.get(step) === status) return [];
    this.shown.set(step, status);
    return [{ step, status }];
  }
}
