import { Crown, GitMerge, RotateCcw } from "lucide-react";
import { useState } from "react";
import { Button, cn, EmptyState, Panel, SectionLabel, Skeleton, Tag } from "@/design";
import { modsApi } from "./api";
import { showError, useResource } from "./hooks";
import { useModsT } from "./i18n";
import type { Conflict } from "./ipc.gen";

function ConflictCard({ c, busy, onPick }: { c: Conflict; busy: boolean; onPick: (modId: string | null) => void }) {
  const { tm } = useModsT();
  const kind = c.target_kind === "xml_value" ? "conflicts.value" : c.target_kind === "file" ? "conflicts.file" : "conflicts.entry";
  return (
    <Panel className="flex flex-col gap-3 px-5 py-4" data-conflict={c.target}>
      <div className="flex items-center gap-3">
        <Tag tone={c.mergeable ? "blue" : "neutral"}>{tm(kind)}</Tag>
        <span className="min-w-0 flex-1 truncate font-mono text-small text-text" title={c.display}>
          {c.display}
        </span>
        {c.same && <Tag tone="ok">{tm("conflicts.same")}</Tag>}
        {c.picked ? (
          <Button variant="ghost" size="sm" icon={<RotateCcw />} disabled={busy} onClick={() => onPick(null)}>
            {tm("conflicts.auto")}
          </Button>
        ) : (
          <Tag>{tm("conflicts.auto")}</Tag>
        )}
      </div>
      <div className="flex flex-col gap-1.5">
        {c.mods.map((m) => {
          const win = c.winner === m.mod_id;
          return (
            <div
              key={m.mod_id}
              className={cn(
                "flex items-center gap-3 rounded-md border px-3 py-2 transition-colors duration-(--dur-fast)",
                win ? "border-ok/40 bg-ok/8" : "border-line",
                !m.enabled && "opacity-55",
              )}
            >
              <span className={cn("inline-flex size-6 items-center justify-center rounded-sm [&_svg]:size-3.5", win ? "bg-ok/15 text-ok" : "text-text-3")}>{win ? <Crown /> : <span className="font-mono text-[11px] tnum">{m.load_order}</span>}</span>
              <span className="min-w-0 flex-1 truncate text-body text-text">{m.name}</span>
              {m.value && <span className="max-w-48 truncate font-mono text-small text-text-3">{m.value}</span>}
              {!m.enabled && <Tag>{tm("conflicts.off")}</Tag>}
              {win ? (
                <Tag tone="ok">{c.picked ? tm("conflicts.picked") : tm("conflicts.wins")}</Tag>
              ) : (
                <Button variant="secondary" size="sm" disabled={busy || !m.enabled} onClick={() => onPick(m.mod_id)}>
                  {tm("conflicts.use")}
                </Button>
              )}
            </div>
          );
        })}
      </div>
    </Panel>
  );
}

export function ConflictsTab() {
  const { tm } = useModsT();
  const conflicts = useResource(() => modsApi().conflicts(), [], true);
  const [busy, setBusy] = useState(false);
  const pick = (c: Conflict, modId: string | null) => {
    setBusy(true);
    modsApi()
      .conflictPick(c.target, modId)
      .then(conflicts.setData)
      .catch(showError)
      .finally(() => setBusy(false));
  };
  if (!conflicts.data)
    return (
      <div className="flex flex-col gap-3">
        {Array.from({ length: 3 }, (_, i) => (
          <Skeleton key={i} className="h-32" rounded="lg" />
        ))}
      </div>
    );
  if (!conflicts.data.length) return <EmptyState icon={<GitMerge />} title={tm("conflicts.empty")} line={tm("conflicts.emptyLine")} />;
  return (
    <div className="flex flex-col gap-4">
      <SectionLabel rule>{tm("conflicts.line")}</SectionLabel>
      {conflicts.data.map((c) => (
        <ConflictCard key={c.target} c={c} busy={busy} onPick={(m) => pick(c, m)} />
      ))}
    </div>
  );
}
