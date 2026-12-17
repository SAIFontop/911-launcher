import { Lock, Undo2 } from "lucide-react";
import { Button, Panel, SectionLabel, Skeleton } from "@/design";
import { useCacheInfo } from "./hooks";
import { formatBytes } from "./model";
import { useRepairT } from "./strings";

/** Folder name (not UI text): `cache::PROTECTED` in l911-repair. */
const PROTECTED_FOLDER = "game-storage";

interface CachePanelProps {
  onOpen(fixId: string): void;
  resetBackupId?: string | null;
  onUndoReset(id: string): void;
  busy?: boolean;
}

/** Cache levels (light / deep, game-storage never touched) and the full reset (SYSTEM.md 2.4). */
export function CachePanel({ onOpen, resetBackupId, onUndoReset, busy }: CachePanelProps) {
  const { rt, lang } = useRepairT();
  const info = useCacheInfo(true);
  const d = info.data;
  return (
    <Panel className="flex flex-col" data-testid="cache-panel">
      <div className="flex h-12 items-center px-5">
        <SectionLabel className="flex-1">{rt("cache.title")}</SectionLabel>
      </div>
      <div className="flex flex-col gap-1 px-2">
        <Level
          name={rt("cache.light")}
          line={rt("cache.lightLine")}
          size={d ? formatBytes(d.light_bytes, lang) : null}
          action={rt("cache.clean")}
          onClick={() => onOpen("repair.cache_clean_light")}
          busy={busy}
          testId="cache-light"
        />
        <Level
          name={rt("cache.full")}
          line={rt("cache.fullLine")}
          size={d ? formatBytes(d.full_bytes, lang) : null}
          action={rt("cache.clean")}
          onClick={() => onOpen("repair.cache_clean_full")}
          busy={busy}
          testId="cache-full"
        />
      </div>
      <div className="mx-5 mt-2 flex items-center gap-2 border-t border-line py-3 text-micro text-text-3 [&>svg]:size-3.5">
        <Lock />
        <span className="flex min-w-0 flex-1 items-center gap-1.5 truncate">
          <span className="font-mono" dir="ltr">
            {PROTECTED_FOLDER}
          </span>
          <span aria-hidden>·</span>
          <span>{rt("cache.protected")}</span>
        </span>
        {d && <span className="font-mono tnum">{formatBytes(d.protected_bytes, lang)}</span>}
      </div>
      <div className="flex items-center gap-3 border-t border-line px-5 py-3">
        <div className="flex min-w-0 flex-1 flex-col">
          <span className="text-body font-medium text-text">{rt("reset.title")}</span>
          <span className="truncate text-micro text-text-3">{resetBackupId ? rt("reset.undo") : rt("reset.line")}</span>
        </div>
        {resetBackupId ? (
          <Button size="sm" variant="secondary" icon={<Undo2 />} disabled={busy} onClick={() => onUndoReset(resetBackupId)}>
            {rt("outcome.undo")}
          </Button>
        ) : (
          <Button size="sm" variant="danger" disabled={busy} onClick={() => onOpen("repair.reset_everything")} data-testid="reset-open">
            {rt("reset.button")}
          </Button>
        )}
      </div>
    </Panel>
  );
}

function Level({ name, line, size, action, onClick, busy, testId }: { name: string; line: string; size: string | null; action: string; onClick(): void; busy?: boolean; testId: string }) {
  return (
    <div className="flex items-center gap-3 rounded-md px-3 py-2" data-testid={testId}>
      <div className="flex min-w-0 flex-1 flex-col">
        <span className="text-body font-medium text-text">{name}</span>
        <span className="truncate text-micro text-text-3">{line}</span>
      </div>
      {size == null ? <Skeleton className="h-4 w-14" /> : <span className="font-mono text-small text-text-2 tnum">{size}</span>}
      <Button size="sm" variant="secondary" disabled={busy} onClick={onClick}>
        {action}
      </Button>
    </div>
  );
}
