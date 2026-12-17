import type { PreflightStepId, ReadinessItem, ReadinessId, StepStatus } from "@/lib/models";
import type { PreflightLineStatus } from "@/design";
import type { PlayPhase } from "./preflight";

/** Which preflight step re-checks each READY line (SYSTEM.md 1.5). */
export const READINESS_STEP: Record<ReadinessId, PreflightStepId> = {
  build: "build",
  mods: "mods",
  cache: "cache",
  vram: "performance",
  crashes: "server",
};

/** Section that holds the details/fix for a READY line. */
export const READINESS_SECTION: Record<ReadinessId, "repair" | "mods" | "performance" | "crashes"> = {
  build: "repair",
  mods: "mods",
  cache: "repair",
  vram: "performance",
  crashes: "crashes",
};

/** Line status while idle comes from the readiness check; during a launch, from the live step. */
export function lineStatus(item: ReadinessItem, phase: PlayPhase, steps: Record<PreflightStepId, StepStatus>): PreflightLineStatus {
  const idle: PreflightLineStatus = item.status === "unknown" ? "pending" : item.status;
  if (phase === "ready" || phase === "running") return idle;
  const st = steps[READINESS_STEP[item.id]];
  switch (st) {
    case "pending":
      return "pending";
    case "running":
      return "checking";
    case "failed":
      return "danger";
    case "warn":
      return "warn";
    default:
      return idle;
  }
}

export function panelTone(items: ReadinessItem[] | undefined, phase: PlayPhase): "ok" | "warn" | "danger" | "busy" {
  if (phase === "checking" || phase === "applying" || phase === "launching") return "busy";
  if (phase === "running") return "ok";
  if (!items) return "busy";
  if (items.some((i) => i.status === "danger")) return "danger";
  if (items.some((i) => i.status === "warn")) return "warn";
  return "ok";
}
