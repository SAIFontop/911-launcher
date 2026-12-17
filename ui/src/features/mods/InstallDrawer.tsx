import { Check, CircleDashed, Loader, ShieldAlert, ShieldCheck, Undo2, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Button, cn, Drawer, Input, SectionLabel, Skeleton, Tag, toast, Toggle } from "@/design";
import { errorCode, modsApi } from "./api";
import { fmtSize, showError } from "./hooks";
import { tmx, useModsT } from "./i18n";
import { PureDots } from "./parts";
import type { InstallOptions, Plan, Progress, StagingInfo, StepState } from "./ipc.gen";

const STEPS = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10] as const;
type Phase = "inspecting" | "review" | "installing" | "done" | "failed";

function StepIcon({ state }: { state: StepState | "pending" }) {
  if (state === "ok") return <Check className="size-3.5 text-ok" />;
  if (state === "running") return <Loader className="size-3.5 animate-spin text-siren-blue motion-reduce:animate-none" />;
  if (state === "failed") return <X className="size-3.5 text-danger" />;
  if (state === "rolled_back") return <Undo2 className="size-3.5 text-warn" />;
  return <CircleDashed className="size-3.5 text-text-3" />;
}

/** Steps 1–10 of SYSTEM.md 2.3 as a live list. */
function StepList({ states, details }: { states: Record<number, StepState>; details: Record<number, string> }) {
  const { tm } = useModsT();
  return (
    <ol className="grid grid-cols-2 gap-x-6 gap-y-1.5" data-steps>
      {STEPS.map((n) => {
        const st = (states[n] ?? "pending") as StepState | "pending";
        return (
          <li key={n} className="flex min-w-0 items-center gap-2" data-step={n} data-state={st}>
            <span
              className={cn(
                "inline-flex size-5 shrink-0 items-center justify-center rounded-full border",
                st === "ok" ? "border-ok/40 bg-ok/10" : st === "running" ? "border-siren-blue/50 bg-siren-blue/10" : st === "failed" ? "border-danger/50 bg-danger/10" : st === "rolled_back" ? "border-warn/50 bg-warn/10" : "border-line",
              )}
            >
              <StepIcon state={st} />
            </span>
            <span className={cn("truncate text-small", st === "pending" ? "text-text-3" : "text-text")}>{tm(`install.steps.${n}`)}</span>
            {details[n] && <span className="truncate font-mono text-[11px] text-text-3">{details[n]}</span>}
          </li>
        );
      })}
    </ol>
  );
}

export function InstallDrawer({ source, onClose, onInstalled }: { source: string | null; onClose: () => void; onInstalled: () => void }) {
  const { tm } = useModsT();
  const api = modsApi();
  const [phase, setPhase] = useState<Phase>("inspecting");
  const [info, setInfo] = useState<StagingInfo | null>(null);
  const [plan, setPlan] = useState<Plan | null>(null);
  const [states, setStates] = useState<Record<number, StepState>>({});
  const [details, setDetails] = useState<Record<number, string>>({});
  const [error, setError] = useState<string | null>(null);
  const [name, setName] = useState("");
  const [consent, setConsent] = useState(false);
  const [targets, setTargets] = useState<Record<string, string>>({});
  const opId = useRef<string | null>(null);

  // Progress events of this operation.
  useEffect(() => {
    let un: (() => void) | undefined;
    let gone = false;
    void api
      .onProgress((p: Progress) => {
        if (opId.current && p.op_id !== opId.current) return;
        opId.current ??= p.op_id;
        setStates((s) => {
          const next = { ...s, [p.step]: p.state };
          // A later step implies the earlier ones finished.
          if (p.state !== "failed" && p.state !== "rolled_back") for (let i = 1; i < p.step; i++) if (next[i] !== "ok") next[i] = "ok";
          return next;
        });
        if (p.detail) setDetails((d) => ({ ...d, [p.step]: p.detail! }));
      })
      .then((u) => (gone ? u() : (un = u)));
    return () => {
      gone = true;
      un?.();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const opts = (): InstallOptions => ({
    name: name.trim() || null,
    accept_plugins: consent,
    targets: Object.entries(targets)
      .filter(([, t]) => t.trim())
      .map(([file, target]) => ({ file, target: target.trim() })),
    disabled: false,
  });

  // Steps 1–5 when a source arrives.
  useEffect(() => {
    if (!source) return;
    let alive = true;
    opId.current = null;
    setPhase("inspecting");
    setInfo(null);
    setPlan(null);
    setStates({ 1: "running" });
    setDetails({});
    setError(null);
    setConsent(false);
    setTargets({});
    (async () => {
      const i = await api.import(source);
      if (!alive) return api.discard(i.staging_id);
      opId.current = i.staging_id;
      setInfo(i);
      setName(i.name);
      const p = await api.plan(i.staging_id, {});
      if (!alive) return;
      setPlan(p);
      setStates((s) => ({ ...s, 1: "ok", 2: "ok", 3: "ok", 4: "ok", 5: "running" }));
      setPhase("review");
    })().catch((e) => {
      if (!alive) return;
      setPhase("failed");
      setError(tmx(`errors.${errorCode(e).code.replace(/\./g, "_")}`, { defaultValue: tmx("errors.unknown") }) + (errorCode(e).detail ? ` — ${errorCode(e).detail}` : ""));
      setStates((s) => {
        const running = Object.entries(s).find(([, v]) => v === "running")?.[0];
        return running ? { ...s, [running]: "failed" } : s;
      });
    });
    return () => {
      alive = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [source]);

  const replan = () => {
    if (!info) return;
    api.plan(info.staging_id, opts()).then(setPlan).catch(showError);
  };

  const install = () => {
    if (!info) return;
    setPhase("installing");
    setStates((s) => ({ ...s, 5: "ok", 6: "ok", 7: "running" }));
    api
      .install(info.staging_id, opts())
      .then((m) => {
        setStates((s) => ({ ...s, 7: "ok", 8: "ok", 9: "ok", 10: "ok" }));
        setPhase("done");
        toast({ tone: "ok", title: tm("install.done"), description: m.name });
        onInstalled();
        setTimeout(onClose, 900);
      })
      .catch((e) => {
        setPhase("failed");
        setStates((s) => ({ ...s, 8: "rolled_back" }));
        setError(tm("install.failed") + (errorCode(e).detail ? ` — ${errorCode(e).detail}` : ""));
      });
  };

  const close = () => {
    if (phase === "installing") return;
    if (info && phase !== "done") void api.discard(info.staging_id);
    onClose();
  };

  const canInstall = phase === "review" && plan != null && !plan.blocked && (!plan.needs_consent || consent) && plan.needs_target.every((f) => targets[f]?.trim());
  const shownOps = plan?.ops.slice(0, 8) ?? [];
  const hiddenOps = (plan?.ops.length ?? 0) - shownOps.length;

  return (
    <Drawer
      open={source != null}
      onOpenChange={(o) => !o && close()}
      title={info?.name ?? tm("install.title")}
      description={info ? [info.version && `v${info.version}`, info.author, tm("install.files", { count: info.files.length, size: fmtSize(info.total_size) })].filter(Boolean).join(" · ") : tm("install.inspecting")}
      closeLabel={tm("install.close")}
      width={560}
      footer={
        <div className="flex w-full items-center gap-3">
          <span className="flex min-w-0 flex-1 items-center gap-2 text-small text-text-3">
            <ShieldCheck className="size-4 shrink-0 text-ok" />
            <span className="truncate">{tm("install.safe")}</span>
          </span>
          <Button variant="ghost" onClick={close} disabled={phase === "installing"}>
            {phase === "done" || phase === "failed" ? tm("install.close") : tm("install.cancel")}
          </Button>
          {phase !== "failed" && phase !== "done" && (
            <Button variant="primary" onClick={install} disabled={!canInstall}>
              {tm("install.install")}
            </Button>
          )}
        </div>
      }
    >
      <div className="flex flex-col gap-5" data-install-phase={phase}>
        <StepList states={states} details={details} />
        {error && (
          <div className="flex items-start gap-3 rounded-md border border-danger/30 bg-danger/10 px-4 py-3 text-small text-text">
            <X className="mt-0.5 size-4 shrink-0 text-danger" />
            <span>{error}</span>
          </div>
        )}
        {phase === "inspecting" && !error && (
          <div className="flex flex-col gap-2">
            <Skeleton className="h-6 w-2/3" />
            <Skeleton className="h-24" />
          </div>
        )}
        {plan && (
          <>
            <label className="flex flex-col gap-1.5">
              <span className="text-small text-text-2">{tm("install.name")}</span>
              <Input value={name} onChange={(e) => setName(e.target.value)} disabled={phase !== "review"} />
            </label>
            <div className="flex flex-col gap-3">
              <SectionLabel rule trailing={<PureDots compat={plan.compat} />}>
                {tm("install.plan")}
              </SectionLabel>
              <div className="flex flex-wrap items-center gap-2">
                <Tag tone="blue">{tm(`kind.${plan.kind}`)}</Tag>
                <Tag>{tm(`category.${plan.category}`)}</Tag>
                {plan.new_files > 0 && <Tag tone="ok">{tm("install.new", { count: plan.new_files })}</Tag>}
                {plan.replaced > 0 && <Tag tone="accent">{tm("install.replace", { count: plan.replaced })}</Tag>}
                {plan.merged > 0 && <Tag tone="blue">{tm("install.merge", { count: plan.merged })}</Tag>}
                {plan.deleted > 0 && <Tag tone="warn">{tm("install.delete", { count: plan.deleted })}</Tag>}
              </div>
              {plan.archives_to_copy.length > 0 && <span className="text-small text-text-3">{tm("install.copy", { list: plan.archives_to_copy.join(", ") })}</span>}
              <div className="flex flex-col divide-y divide-line rounded-md border border-line" data-plan-ops>
                {shownOps.map((o) => (
                  <div key={o.target} className="flex items-center gap-3 px-3 py-2">
                    <Tag tone={o.change === "delete" ? "warn" : o.change === "new" ? "ok" : o.change === "merge" ? "blue" : "neutral"}>{tm(`install.change.${o.change}`)}</Tag>
                    <span className="flex min-w-0 flex-1 flex-col">
                      <span className="truncate font-mono text-small text-text-2" title={o.display}>
                        {o.display}
                      </span>
                      {o.conflicts_with.length > 0 && <span className="truncate text-[11px] text-warn">{tm("install.conflictsWith", { names: o.conflicts_with.join(", ") })}</span>}
                    </span>
                  </div>
                ))}
                {hiddenOps > 0 && <div className="px-3 py-2 text-small text-text-3">{tm("install.more", { count: hiddenOps })}</div>}
              </div>
            </div>
            {plan.warnings.length > 0 && (
              <div className="flex flex-col gap-1.5">
                {plan.warnings.map((w, i) => (
                  <div key={i} className="flex items-center gap-2 text-small">
                    <span className={cn("size-1.5 shrink-0 rounded-full", w.severity === "danger" ? "bg-danger" : w.severity === "warn" ? "bg-warn" : "bg-text-3")} />
                    <span className="text-text-2">{tm(`warn.${w.code}`, { defaultValue: w.code })}</span>
                    {w.file && <span className="min-w-0 truncate font-mono text-[11px] text-text-3">{w.file}</span>}
                  </div>
                ))}
              </div>
            )}
            {plan.needs_target.length > 0 && (
              <div className="flex flex-col gap-2">
                <SectionLabel rule>{tm("install.needsTarget")}</SectionLabel>
                {plan.needs_target.map((f) => (
                  <label key={f} className="flex flex-col gap-1">
                    <span className="truncate font-mono text-small text-text-2">{f}</span>
                    <Input value={targets[f] ?? ""} placeholder={tm("install.targetHint")} onChange={(e) => setTargets((t) => ({ ...t, [f]: e.target.value }))} onBlur={replan} />
                  </label>
                ))}
              </div>
            )}
            {plan.needs_consent && (
              <div className="flex items-start gap-3 rounded-md border border-danger/30 bg-danger/10 px-4 py-3">
                <ShieldAlert className="mt-0.5 size-4 shrink-0 text-danger" />
                <span className="flex-1 text-small text-text">{tm("install.consent")}</span>
                <Toggle checked={consent} onCheckedChange={setConsent} label={tm("install.consentAccept")} />
              </div>
            )}
            {plan.blocked && <span className="text-small text-danger">{tm("install.blocked")}</span>}
          </>
        )}
      </div>
    </Drawer>
  );
}
