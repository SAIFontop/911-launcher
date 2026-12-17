import { ArrowRight, Check, CircleAlert, Minus, TriangleAlert } from "lucide-react";
import { useRef, type ReactNode } from "react";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import { Button, cn, Drawer, LiveDot, SectionLabel } from "@/design";
import { PREFLIGHT_STEPS, type PreflightStepId, type ReadinessItem, type StepStatus } from "@/lib/models";
import { READINESS_SECTION, READINESS_STEP } from "./readiness";

const STEP_ICON: Record<StepStatus, ReactNode> = {
  pending: <span className="block size-1.5 rounded-full bg-text-3" />,
  running: <LiveDot tone="blue" />,
  ok: <Check className="text-ok" strokeWidth={2.25} />,
  warn: <TriangleAlert className="text-warn" strokeWidth={1.75} />,
  skipped: <Minus className="text-text-3" strokeWidth={1.75} />,
  failed: <CircleAlert className="text-danger" strokeWidth={1.75} />,
};

const STATUS_TONE = { ok: "text-ok", warn: "text-warn", danger: "text-danger", unknown: "text-text-3" } as const;

/** One line under the title: the result, or why the line has no value yet. */
function statusLine(item: ReadinessItem, t: TFunction): string {
  if (item.status === "unknown") return t(`ready.unavailable.${item.reason ?? "noSource"}`);
  if (item.id === "build" && item.reason === "notEnforced") return t("ready.build.notEnforced", item.params);
  return t(`ready.${item.id}.${item.status}`, item.params);
}

interface PreflightDrawerProps {
  item: ReadinessItem | null;
  open: boolean;
  onOpenChange(open: boolean): void;
  /** Live step states of the current launch (null when idle). */
  steps: Record<PreflightStepId, StepStatus> | null;
  onOpenSection(path: string): void;
}

/** Side drawer behind each READY line: what it means, the pipeline, and where to fix it. */
export function PreflightDrawer({ item: next, open, onOpenChange, steps, onOpenSection }: PreflightDrawerProps) {
  const { t } = useTranslation();
  // Keep the last item so the content stays put while the drawer animates out.
  const last = useRef(next);
  if (next) last.current = next;
  const item = next ?? last.current;
  if (!item) return null;
  const section = READINESS_SECTION[item.id];
  const related = READINESS_STEP[item.id];

  return (
    <Drawer
      open={open}
      onOpenChange={onOpenChange}
      closeLabel={t("common.close")}
      title={t(`ready.${item.id}.label`)}
      description={<span className={STATUS_TONE[item.status]}>{statusLine(item, t)}</span>}
      footer={
        <Button variant="secondary" className="flex-1" onClick={() => onOpenSection(`/${section}`)}>
          {t("ready.open", { section: t(`nav.${section}`) })}
          <ArrowRight className="rtl:rotate-180" />
        </Button>
      }
    >
      <div className="flex flex-col gap-6">
        <p className="text-body text-text-2">{t(`ready.${item.id}.why`)}</p>
        <div className="flex flex-col gap-2">
          <SectionLabel>{t("preflight.title")}</SectionLabel>
          <ol className="flex flex-col">
            {PREFLIGHT_STEPS.map((s, i) => {
              const st = steps?.[s] ?? "pending";
              return (
                <li
                  key={s}
                  className={cn(
                    "flex h-9 items-center gap-3 rounded-md px-2",
                    s === related && "bg-hover",
                  )}
                >
                  <span className="w-4 font-mono text-small text-text-3 tnum">{i + 1}</span>
                  <span className="inline-flex size-4 items-center justify-center [&_svg]:size-4">{STEP_ICON[st]}</span>
                  <span className={cn("flex-1 text-body", s === related ? "text-text" : "text-text-2")}>
                    {t(`preflight.step.${s}`)}
                  </span>
                  <span className="text-small text-text-3">{t(`preflight.status.${st}`)}</span>
                </li>
              );
            })}
          </ol>
        </div>
      </div>
    </Drawer>
  );
}
