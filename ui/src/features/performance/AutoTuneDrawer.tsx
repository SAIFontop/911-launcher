import { Check } from "lucide-react";
import { useEffect, useState } from "react";
import { Button, cn, Drawer, StatusPill } from "@/design";
import { perfApi } from "./api";
import { showError } from "./hooks";
import { usePerfT } from "./i18n";
import type { AutoTuneView } from "./ipc.gen";
import { fmt } from "./stats";

export function AutoTuneDrawer({ open, onOpenChange }: { open: boolean; onOpenChange: (v: boolean) => void }) {
  const { tp } = usePerfT();
  const api = perfApi();
  const [view, setView] = useState<AutoTuneView | null>(null);
  const [target, setTarget] = useState<number | null>(null);

  useEffect(() => {
    if (!open) return;
    api.autotuneState().then(setView).catch(showError);
    api
      .settings()
      .then((s) => setTarget(s.autotune_target_low1 ?? 60))
      .catch(() => {});
    let un: (() => void) | undefined;
    void api.onAutotune(setView).then((u) => (un = u));
    return () => un?.();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  const active = view && (view.tune.phase === "measure");
  const steps = view?.tune.steps ?? [];

  return (
    <Drawer
      open={open}
      onOpenChange={onOpenChange}
      title={tp("autotune.title")}
      description={tp("autotune.line")}
      closeLabel={tp("actions.close")}
      width={440}
      footer={
        <div className="flex items-center gap-2">
          {active ? (
            <>
              <Button variant="secondary" onClick={() => api.autotuneNext(null).then(setView).catch(showError)}>
                {tp("actions.next")}
              </Button>
              <Button variant="danger" onClick={() => api.autotuneCancel().then(() => setView(null)).catch(showError)}>
                {tp("actions.cancel")}
              </Button>
            </>
          ) : (
            <Button variant="secondary" onClick={() => api.autotuneStart().then(setView).catch(showError)}>
              {tp("actions.start")}
            </Button>
          )}
        </div>
      }
    >
      <div className="flex flex-col gap-5">
        <div className="flex items-baseline justify-between">
          <span className="text-micro font-semibold tracking-[0.06em] text-text-2 uppercase">{tp("autotune.target")}</span>
          <span className="font-mono text-h2 text-text tnum">{`${fmt(view?.tune.target_low1 ?? target)} ${tp("unit.fps")}`}</span>
        </div>
        {view && (
          <div className="glass rounded-md px-4 py-3 text-body text-text" data-autotune-instruction>
            {tp(`autotune.instruction.${view.instruction}`, { scene: view.scene })}
          </div>
        )}
        {view?.tune.phase === "done" && (
          <StatusPill tone={view.tune.target_reached ? "ok" : "warn"}>{view.tune.target_reached ? tp("autotune.reached") : tp("autotune.notReached")}</StatusPill>
        )}
        <ol className="flex flex-col gap-1">
          {steps.map((s, i) => {
            const best = view?.tune.best === i;
            return (
              <li key={i} className={cn("flex items-center gap-3 rounded-md px-3 py-2", best ? "bg-press" : i === steps.length - 1 && active ? "bg-hover" : "")}>
                <span className="w-16 shrink-0 text-small text-text-3">{tp("autotune.step", { n: i + 1 })}</span>
                <span className="min-w-0 flex-1 truncate font-mono text-small text-text-2">
                  {s.changed ? tp("autotune.lowered", { key: s.changed[0], from: fmt(s.changed[1]), to: fmt(s.changed[2]) }) : tp("autotune.start")}
                </span>
                <span className="font-mono text-body text-text tnum">{s.measured ? fmt(s.measured.low1) : "—"}</span>
                {best && <Check className="size-4 text-ok" strokeWidth={1.75} />}
              </li>
            );
          })}
        </ol>
      </div>
    </Drawer>
  );
}
