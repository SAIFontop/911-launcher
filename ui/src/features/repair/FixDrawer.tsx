import { useNavigate } from "@tanstack/react-router";
import { ArrowRight, CircleAlert, CircleCheck, ExternalLink, Info, Lock, RotateCcw, TriangleAlert, Undo2 } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { Button, Drawer, Skeleton, StatusPill, Tag, cn, toast, type Tone } from "@/design";
import { useApplyFix, usePlan, useProgress, useUndo } from "./hooks";
import type { ChangeAction, CheckResult, FixOutcome, FixPlan } from "./ipc.gen";
import { formatBytes } from "./model";
import { repairSource } from "./source";
import { useRepairT } from "./strings";

const ACTION_TONE: Record<ChangeAction, string> = {
  delete: "text-danger border-danger/30 bg-danger/10",
  write: "text-warn border-warn/30 bg-warn/10",
  restore: "text-siren-blue border-siren-blue/30 bg-siren-blue/10",
  backup: "text-ok border-ok/30 bg-ok/10",
  keep: "text-text-2 border-line bg-hover",
  navigate: "text-text-2 border-line bg-hover",
  open: "text-text-2 border-line bg-hover",
};

interface FixDrawerProps {
  /** Fix id, `all` for "Repair all", or `null` when closed. */
  fixId: string | null;
  /** The result the fix was opened from (its evidence is shown). */
  from?: CheckResult | null;
  onClose(): void;
  /** Called once after a fix or undo changed something (the page scans again). */
  onChanged(): void;
}

type Phase = { kind: "plan" } | { kind: "applying" } | { kind: "outcome"; outcomes: FixOutcome[] } | { kind: "undone" };

/**
 * Plan → confirm → progress → result, for every fix (DESIGN.md §9: "what will change" before each
 * fix). Nothing changes until the user presses Apply, which sends the plan's single-use token.
 */
export function FixDrawer({ fixId, from, onClose, onChanged }: FixDrawerProps) {
  const { rt } = useRepairT();
  const [phase, setPhase] = useState<Phase>({ kind: "plan" });
  const plan = usePlan(phase.kind === "plan" ? fixId : null);
  const apply = useApplyFix();
  const undo = useUndo();
  const progress = useProgress(["fix", "reset", "cache_clean"], phase.kind === "applying");

  useEffect(() => setPhase({ kind: "plan" }), [fixId]);

  const p = plan.data;
  const title = fixId ? rt(`fix.${fixId}`, { defaultValue: fixId }) : "";
  const isReset = fixId === "repair.reset_everything";

  const run = async () => {
    if (!fixId || !p?.token) return;
    setPhase({ kind: "applying" });
    try {
      const outcomes = await apply.mutateAsync({ fixId, token: p.token });
      if (outcomes.length === 1 && outcomes[0].status === "needs_confirm") {
        // The token expired (10 min) or was used: show the fresh plan again.
        setPhase({ kind: "plan" });
        void plan.refetch();
        return;
      }
      setPhase({ kind: "outcome", outcomes });
      onChanged();
    } catch (e) {
      setPhase({ kind: "outcome", outcomes: [failedOutcome(fixId, e)] });
    }
  };

  const doUndo = async (backupId: string) => {
    try {
      await undo.mutateAsync(backupId);
      setPhase({ kind: "undone" });
      toast({ tone: "ok", title: rt("outcome.undone") });
      onChanged();
    } catch (e) {
      toast({ tone: "danger", title: rt("outcome.undoFailed"), description: errorText(e) });
    }
  };

  let body: ReactNode;
  let footer: ReactNode;
  if (phase.kind === "applying") {
    body = <Applying progress={progress ? progress.done / Math.max(1, progress.total) : null} />;
    footer = null;
  } else if (phase.kind === "outcome") {
    const backups = phase.outcomes.map((o) => o.backup_id).filter((b): b is string => !!b);
    body = <Outcome outcomes={phase.outcomes} />;
    footer = (
      <>
        {backups.length === 1 && (
          <Button variant="secondary" icon={<Undo2 />} disabled={undo.isPending} onClick={() => void doUndo(backups[0])} data-testid="fix-undo">
            {rt("outcome.undo")}
          </Button>
        )}
        <span className="flex-1" />
        <Button variant="secondary" onClick={onClose}>
          {rt("drawer.close")}
        </Button>
      </>
    );
  } else if (phase.kind === "undone") {
    body = <Result icon={<RotateCcw className="text-ok" />} title={rt("outcome.undone")} />;
    footer = (
      <>
        <span className="flex-1" />
        <Button variant="secondary" onClick={onClose}>
          {rt("drawer.close")}
        </Button>
      </>
    );
  } else if (plan.isLoading || !p) {
    body = plan.isError ? <Result icon={<CircleAlert className="text-danger" />} title={rt("error.load")} line={errorText(plan.error)} /> : <PlanSkeleton />;
    footer = null;
  } else if (p.kind === "guidance") {
    body = <Guidance plan={p} from={from} />;
    footer = (
      <>
        <span className="flex-1" />
        <Button variant="ghost" onClick={onClose}>
          {rt("drawer.close")}
        </Button>
        {p.link && (
          <Button variant="primary" icon={<ExternalLink />} onClick={() => void repairSource.openLink(p.link!).catch((e) => toast({ tone: "danger", title: rt("error.generic"), description: errorText(e) }))}>
            {rt("drawer.openLink")}
          </Button>
        )}
      </>
    );
  } else if (p.kind === "route") {
    body = <PlanView plan={p} from={from} />;
    footer = <RouteFooter route={p.route ?? "/"} fixId={p.fix_id} onClose={onClose} />;
  } else {
    body = <PlanView plan={p} from={from} />;
    footer = (
      <>
        {p.blocked === "no_candidate" && p.route ? <RouteFooter route={p.route} fixId="settings.paths" onClose={onClose} inline /> : null}
        <span className="flex-1" />
        <Button variant="ghost" onClick={onClose}>
          {rt("drawer.cancel")}
        </Button>
        <Button variant={isReset ? "danger" : "primary"} disabled={!p.can_apply || !p.token} onClick={() => void run()} data-testid="fix-apply">
          {isReset ? rt("drawer.applyReset") : rt("drawer.apply")}
        </Button>
      </>
    );
  }

  return (
    <Drawer
      open={!!fixId}
      onOpenChange={(o) => !o && phase.kind !== "applying" && onClose()}
      title={title}
      description={phase.kind === "plan" && p?.kind === "guidance" ? rt("plan.steps") : phase.kind === "plan" ? rt("plan.title") : undefined}
      closeLabel={rt("drawer.close")}
      footer={footer}
      width={460}
    >
      <div data-testid="fix-drawer" data-phase={phase.kind}>
        {body}
      </div>
    </Drawer>
  );
}

function RouteFooter({ route, fixId, onClose, inline }: { route: string; fixId: string; onClose(): void; inline?: boolean }) {
  const { rt } = useRepairT();
  const navigate = useNavigate();
  return (
    <>
      {!inline && <span className="flex-1" />}
      <Button
        variant={inline ? "secondary" : "primary"}
        icon={<ArrowRight className="rtl:rotate-180" />}
        onClick={() => {
          onClose();
          void navigate({ to: route, search: { fix: fixId } as never });
        }}
      >
        {rt("drawer.goTo")}
      </Button>
    </>
  );
}

function PlanView({ plan: p, from }: { plan: FixPlan; from?: CheckResult | null }) {
  const { rt, lang } = useRepairT();
  const reversibleTone: Tone = p.reversible ? "ok" : "warn";
  const partly = p.reversible && p.notes.includes("plan.note.cache_not_backed_up");
  return (
    <div className="flex flex-col gap-5" data-testid="fix-plan">
      <div className="flex flex-wrap items-center gap-2">
        {p.kind === "run" && (
          <Tag tone={partly ? "warn" : reversibleTone} icon={p.reversible ? <Undo2 /> : <TriangleAlert />}>
            {partly ? rt("plan.partlyReversible") : p.reversible ? rt("plan.reversible") : rt("plan.notReversible")}
          </Tag>
        )}
        {p.needs_game_closed && <Tag icon={<Lock />}>{rt("plan.needsClosed")}</Tag>}
        {p.total_files > 0 && (
          <Tag mono>
            {p.total_bytes > 0
              ? rt("plan.total", { size: formatBytes(p.total_bytes, lang), files: p.total_files.toLocaleString(lang === "ar" ? "ar-u-nu-latn" : "en") })
              : rt("plan.files", { files: p.total_files })}
          </Tag>
        )}
      </div>
      {p.blocked && (
        <StatusPill tone={p.blocked === "nothing_to_do" ? "ok" : "warn"} className="self-start">
          {rt(`plan.blocked.${p.blocked}`, { defaultValue: p.blocked })}
        </StatusPill>
      )}
      {p.includes.length > 0 && (
        <div className="flex flex-col gap-2">
          <span className="text-micro font-semibold tracking-[0.06em] text-text-3 uppercase">{rt("plan.includes")}</span>
          <div className="flex flex-wrap gap-2">
            {p.includes.map((id) => (
              <Tag key={id}>{rt(`fix.${id}`, { defaultValue: id })}</Tag>
            ))}
          </div>
        </div>
      )}
      {p.changes.length > 0 && (
        <ul className="flex flex-col divide-y divide-line/60 rounded-md border border-line" data-testid="plan-changes">
          {p.changes.map((c, i) => (
            <li key={`${c.action}-${c.target}-${i}`} className="flex items-start gap-3 px-3 py-2.5">
              <span className={cn("mt-0.5 inline-flex h-5 shrink-0 items-center rounded-sm border px-1.5 text-micro font-semibold tracking-[0.04em] uppercase", ACTION_TONE[c.action])}>
                {rt(`plan.action.${c.action}`)}
              </span>
              <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                <span className="truncate font-mono text-small text-text" dir="ltr" title={c.target}>
                  {c.target}
                </span>
                {c.note && <span className="text-micro text-text-3">{rt(`plan.note.${c.note}`, { defaultValue: c.note })}</span>}
              </span>
              {(c.bytes != null || c.files != null) && (
                <span className="shrink-0 font-mono text-micro text-text-2 tnum">{c.bytes != null ? formatBytes(c.bytes, lang) : `${c.files}`}</span>
              )}
            </li>
          ))}
        </ul>
      )}
      {p.notes.length > 0 && (
        <ul className="flex flex-col gap-2">
          {p.notes.map((n) => (
            <li key={n} className="flex items-start gap-2 text-small text-text-2 [&>svg]:mt-0.5 [&>svg]:size-4 [&>svg]:shrink-0">
              <Info className="text-siren-blue" />
              <span>{rt(n, { defaultValue: n })}</span>
            </li>
          ))}
        </ul>
      )}
      {from && from.evidence.length > 0 && <Evidence lines={from.evidence} />}
    </div>
  );
}

function Guidance({ plan: p, from }: { plan: FixPlan; from?: CheckResult | null }) {
  const { rt } = useRepairT();
  return (
    <div className="flex flex-col gap-5" data-testid="fix-guidance">
      <ol className="flex flex-col gap-3">
        {p.notes.map((n, i) => (
          <li key={n} className="flex items-start gap-3">
            <span className="glass inline-flex size-6 shrink-0 items-center justify-center rounded-full font-mono text-micro text-text tnum">{i + 1}</span>
            <span className="pt-0.5 text-body text-text">{rt(n, { defaultValue: n })}</span>
          </li>
        ))}
      </ol>
      {from && from.evidence.length > 0 && <Evidence lines={from.evidence} />}
    </div>
  );
}

function Evidence({ lines }: { lines: string[] }) {
  const { rt } = useRepairT();
  return (
    <div className="flex flex-col gap-2">
      <span className="text-micro font-semibold tracking-[0.06em] text-text-3 uppercase">{rt("drawer.evidence")}</span>
      <pre className="max-h-36 overflow-auto rounded-md border border-line bg-bg/40 px-3 py-2 font-mono text-micro whitespace-pre-wrap text-text-2" dir="ltr">
        {lines.join("\n")}
      </pre>
    </div>
  );
}

function Applying({ progress }: { progress: number | null }) {
  const { rt } = useRepairT();
  return (
    <div className="flex flex-col items-center gap-5 py-16" data-testid="fix-applying">
      <span className="text-h2 font-semibold text-text">{rt("drawer.applying")}</span>
      <div className="h-1.5 w-full overflow-hidden rounded-full bg-hover">
        {progress == null ? (
          <Skeleton className="h-full w-full" rounded="full" />
        ) : (
          <div
            className="h-full rounded-full bg-accent shadow-[0_0_12px_var(--color-accent-glow)] transition-[width] duration-(--dur-base) ease-launch"
            style={{ width: `${Math.max(4, Math.round(progress * 100))}%` }}
          />
        )}
      </div>
    </div>
  );
}

function Outcome({ outcomes }: { outcomes: FixOutcome[] }) {
  const { rt, lang } = useRepairT();
  const failed = outcomes.every((o) => o.status === "failed");
  const partial = !failed && outcomes.some((o) => o.status === "partial" || o.status === "failed");
  const files = outcomes.reduce((s, o) => s + o.changed_files, 0);
  const freed = outcomes.reduce((s, o) => s + o.freed_bytes, 0);
  const errors = outcomes.flatMap((o) => o.errors);
  const backups = outcomes.map((o) => o.backup_id).filter(Boolean) as string[];
  return (
    <div className="flex flex-col gap-5" data-testid="fix-outcome" data-status={failed ? "failed" : partial ? "partial" : "done"}>
      <Result
        icon={failed ? <CircleAlert className="text-danger" /> : partial ? <TriangleAlert className="text-warn" /> : <CircleCheck className="text-ok" />}
        title={rt(failed ? "outcome.failed" : partial ? "outcome.partial" : "outcome.done")}
      />
      <div className="flex flex-wrap justify-center gap-2">
        {files > 0 && <Tag mono>{rt("outcome.changed", { files })}</Tag>}
        {freed > 0 && <Tag mono>{rt("outcome.freed", { size: formatBytes(freed, lang) })}</Tag>}
        {backups.map((b) => (
          <Tag key={b} mono tone="ok" icon={<Undo2 />}>
            {rt("outcome.backup", { id: b.slice(0, 10) })}
          </Tag>
        ))}
      </div>
      {errors.length > 0 && (
        <div className="flex flex-col gap-2">
          <span className="text-micro font-semibold tracking-[0.06em] text-danger uppercase">{rt("outcome.errors")}</span>
          <pre className="max-h-40 overflow-auto rounded-md border border-danger/30 bg-danger/5 px-3 py-2 font-mono text-micro whitespace-pre-wrap text-text-2" dir="ltr">
            {errors.join("\n")}
          </pre>
        </div>
      )}
    </div>
  );
}

function Result({ icon, title, line }: { icon: ReactNode; title: string; line?: string }) {
  return (
    <div className="flex flex-col items-center gap-3 py-8 text-center [&>span>svg]:size-10 [&>span>svg]:stroke-[1.5]">
      <span className="inline-flex">{icon}</span>
      <span className="text-h2 font-semibold text-text">{title}</span>
      {line && <span className="text-small text-text-2">{line}</span>}
    </div>
  );
}

function PlanSkeleton() {
  return (
    <div className="flex flex-col gap-3" aria-busy>
      <Skeleton className="h-7 w-48" />
      <Skeleton className="h-12 w-full" />
      <Skeleton className="h-12 w-full" />
      <Skeleton className="h-12 w-full" />
    </div>
  );
}

export function errorText(e: unknown): string {
  if (e && typeof e === "object") {
    const o = e as { detail?: string | null; code?: string; message?: string };
    return o.detail ?? o.message ?? o.code ?? String(e);
  }
  return String(e);
}

function failedOutcome(fixId: string, e: unknown): FixOutcome {
  return { fix_id: fixId, status: "failed", changed_files: 0, freed_bytes: 0, errors: [errorText(e)], notes: [], plan: null, route: null, link: null, backup_id: null };
}
