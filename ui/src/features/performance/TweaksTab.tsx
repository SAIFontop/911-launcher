import { RotateCcw, ShieldCheck, Wand2 } from "lucide-react";
import { useEffect, useState } from "react";
import { Button, cn, Panel, SectionLabel, Skeleton, Tag, toast, Toggle, Tooltip } from "@/design";
import { perfApi } from "./api";
import { showError, useResource } from "./hooks";
import { tweakKey, usePerfT } from "./i18n";
import type { TweakInfo, TweakLevel } from "./ipc.gen";
import { Meter } from "./Metric";
import { fmt } from "./stats";

const LEVELS: TweakLevel[] = ["game_settings", "game_data", "windows", "process", "driver"];

function TweakRow({ t, busy, onToggle }: { t: TweakInfo; busy: boolean; onToggle: (on: boolean) => void }) {
  const { tp } = usePerfT();
  const k = tweakKey(t.id);
  const on = t.kind === "session" ? t.enabled : t.applied;
  const measured = t.fps_before != null && t.fps_after != null;
  return (
    <div className={cn("flex items-center gap-4 px-5 py-3", !t.available && "opacity-60")} data-tweak={t.id}>
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="flex items-center gap-2">
          <span className="truncate text-body font-medium text-text">{tp(`tweaks.item.${k}.name`)}</span>
          <Tag tone={t.kind === "session" ? "blue" : "neutral"}>{tp(`tweaks.kind.${t.kind}`)}</Tag>
          {t.needs_admin && <Tag icon={<ShieldCheck />}>{tp("tweaks.admin")}</Tag>}
        </span>
        <span className="truncate text-small text-text-3">{t.available ? tp(`tweaks.item.${k}.line`) : (t.detail ?? tp("tweaks.unavailable"))}</span>
      </div>
      {measured && (
        <span className={cn("font-mono text-small tnum", t.fps_after! >= t.fps_before! ? "text-ok" : "text-danger")}>
          {tp("tweaks.measured", { before: fmt(t.fps_before, 1), after: fmt(t.fps_after, 1) })}
        </span>
      )}
      {t.kind === "notice" ? (
        <Tooltip content={t.detail ?? ""}>
          <span>
            <Tag tone={t.applied ? "ok" : "neutral"}>{t.applied ? tp("tweaks.on") : tp("tweaks.off")}</Tag>
          </span>
        </Tooltip>
      ) : t.available ? (
        <Toggle checked={on} disabled={busy} label={tp(`tweaks.item.${k}.name`)} onCheckedChange={onToggle} />
      ) : (
        <Tooltip content={t.detail ?? tp("tweaks.unavailable")}>
          <span>
            <Toggle checked={false} disabled label={tp(`tweaks.item.${k}.name`)} onCheckedChange={() => {}} />
          </span>
        </Tooltip>
      )}
    </div>
  );
}

export function TweaksTab({ onAutoTune }: { onAutoTune: () => void }) {
  const { tp } = usePerfT();
  const api = perfApi();
  const tweaks = useResource(() => api.tweaks());
  const vram = useResource(() => api.vramEstimate());
  const [busy, setBusy] = useState<string | null>(null);

  useEffect(() => {
    let un: (() => void) | undefined;
    void api.onTweaks(() => {
      tweaks.reload();
      vram.reload();
    }).then((u) => (un = u));
    return () => un?.();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const toggle = (t: TweakInfo, on: boolean) => {
    setBusy(t.id);
    (on ? api.tweakApply(t.id) : api.tweakRevert(t.id))
      .then((list) => {
        tweaks.setData(list);
        vram.reload();
        toast({ tone: "ok", title: on ? tp("tweaks.applied") : tp("tweaks.reverted"), description: tp(`tweaks.item.${tweakKey(t.id)}.name`) });
      })
      .catch(showError)
      .finally(() => setBusy(null));
  };

  const revertAll = () => {
    setBusy("*");
    api
      .revertAll()
      .then((r) => {
        tweaks.reload();
        vram.reload();
        if (r.failed.length) toast({ tone: "warn", title: tp("tweaks.revertFailed", { count: r.failed.length }), description: r.failed.map((f) => f[0]).join(", ") });
        else toast({ tone: "ok", title: tp("tweaks.revertedAll") });
      })
      .catch(showError)
      .finally(() => setBusy(null));
  };

  const v = vram.data;
  return (
    <div className="flex flex-col gap-4">
      <Panel className="flex items-center gap-6 px-5 py-4">
        <div className="flex min-w-0 flex-1 flex-col gap-2">
          <div className="flex items-baseline gap-3">
            <SectionLabel>{tp("tweaks.vramTitle")}</SectionLabel>
            {v && (
              <span className="font-mono text-small text-text-2 tnum">
                {tp("tweaks.vramLine", { used: fmt(v.total_mb / 1024, 1), total: fmt((v.budget_mb ?? 0) / 1024, 1), pct: fmt(v.usage_pct) })}
              </span>
            )}
            {v?.factor != null && v.factor !== 1 && <span className="text-small text-text-3">{tp("tweaks.vramLearnt", { factor: fmt(v.factor, 2) })}</span>}
          </div>
          {v ? <Meter pct={v.usage_pct} /> : <Skeleton className="h-1.5" rounded="full" />}
        </div>
        <Button variant="secondary" icon={<Wand2 />} onClick={onAutoTune}>
          {tp("actions.autotune")}
        </Button>
        <Button variant="danger" icon={<RotateCcw />} disabled={busy != null} onClick={revertAll}>
          {tp("actions.revertAll")}
        </Button>
      </Panel>

      {!tweaks.data ? (
        <Panel className="flex flex-col gap-3 p-5">
          {Array.from({ length: 6 }, (_, i) => (
            <Skeleton key={i} className="h-10" />
          ))}
        </Panel>
      ) : (
        <div className="grid grid-cols-2 items-start gap-4">
          {[LEVELS.slice(0, 2), LEVELS.slice(2)].map((col, ci) => (
            <div key={ci} className="flex flex-col gap-4">
              {col.map((level) => {
                const items = tweaks.data!.filter((t) => t.level === level);
                if (!items.length) return null;
                return (
                  <Panel key={level} className="flex flex-col py-2">
                    <SectionLabel className="px-5 pt-2 pb-1">{tp(`tweaks.level.${level}`)}</SectionLabel>
                    <div className="flex flex-col divide-y divide-line">
                      {items.map((t) => (
                        <TweakRow key={t.id} t={t} busy={busy != null} onToggle={(on) => toggle(t, on)} />
                      ))}
                    </div>
                  </Panel>
                );
              })}
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
