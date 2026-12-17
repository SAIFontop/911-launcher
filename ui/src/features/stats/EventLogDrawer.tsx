import { ScrollText } from "lucide-react";
import { useState } from "react";
import { Button, Drawer, EmptyState, Select, Skeleton } from "@/design";
import { useEvents } from "./hooks";
import { eventDetail, formatClock, formatDate } from "./format";
import { useStatsT } from "./strings";

const ALL = "__all";

/** Every logged event (SYSTEM.md 2.7 events_log), newest first, filterable by kind. */
export function EventLogDrawer({ open, onOpenChange }: { open: boolean; onOpenChange(open: boolean): void }) {
  const { st, lang } = useStatsT();
  const [kind, setKind] = useState(ALL);
  const q = useEvents({ kinds: kind === ALL ? [] : [kind], since: null, until: null }, open);
  const pages = q.data?.pages ?? [];
  const rows = pages.flatMap((p) => p.rows);
  const kinds = pages[0]?.kinds ?? [];
  const label = (k: string) => st(`events.kind.${k}`, { defaultValue: k });

  return (
    <Drawer
      open={open}
      onOpenChange={onOpenChange}
      title={st("events.title")}
      description={st("events.description")}
      closeLabel={st("events.close")}
      width={520}
      footer={
        q.hasNextPage ? (
          <Button variant="secondary" onClick={() => void q.fetchNextPage()} disabled={q.isFetchingNextPage}>
            {st("events.more")}
          </Button>
        ) : undefined
      }
    >
      <div className="flex flex-col gap-3" data-testid="stats-events">
        <Select
          label={st("events.filter")}
          value={kind}
          onValueChange={setKind}
          options={[{ value: ALL, label: st("events.all") }, ...kinds.map((k) => ({ value: k.kind, label: `${label(k.kind)} · ${k.count}` }))]}
          className="self-start"
        />
        {q.isLoading ? (
          [0, 1, 2, 3, 4].map((i) => <Skeleton key={i} className="h-10" />)
        ) : rows.length === 0 ? (
          <EmptyState icon={<ScrollText />} title={st("events.empty")} />
        ) : (
          <ol className="flex flex-col">
            {rows.map((e) => (
              <li key={e.id} className="grid grid-cols-[92px_minmax(0,1fr)] items-baseline gap-3 border-b border-line py-2 last:border-b-0">
                <span className="text-small text-text-3 tnum">{`${formatDate(e.at, lang)} ${formatClock(e.at, lang)}`}</span>
                <span className="flex min-w-0 flex-col">
                  <span className={e.kind === "CrashDetected" ? "text-body text-siren-red" : "text-body text-text"}>{label(e.kind)}</span>
                  <span className="truncate font-mono text-small text-text-2">{eventDetail(e.kind, e.payload_json)}</span>
                </span>
              </li>
            ))}
          </ol>
        )}
      </div>
    </Drawer>
  );
}
