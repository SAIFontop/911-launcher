import { ChevronDown, CircleAlert, CircleCheck, Info, TriangleAlert } from "lucide-react";
import { useState, type ReactNode } from "react";
import { Button, cn } from "@/design";
import type { CheckResult, Severity } from "./ipc.gen";
import { SEVERITY_TONE, checkDetails, checkLine, checkName, groupBySeverity } from "./model";
import { useRepairT } from "./strings";

const ICON: Record<Severity, ReactNode> = {
  error: <CircleAlert className="text-danger" />,
  warning: <TriangleAlert className="text-warn" />,
  info: <Info className="text-siren-blue" />,
  ok: <CircleCheck className="text-ok" />,
};

const TEXT_TONE: Record<string, string> = { danger: "text-danger", warn: "text-warn", blue: "text-siren-blue", ok: "text-ok" };

interface ResultsListProps {
  results: CheckResult[];
  showPassed: boolean;
  onFix(fixId: string, result: CheckResult): void;
  busy?: boolean;
}

/** Results ordered by severity; each problem row has its one-click fix (DESIGN.md §9). */
export function ResultsList({ results, showPassed, onFix, busy }: ResultsListProps) {
  const { rt } = useRepairT();
  const groups = groupBySeverity(results).filter((g) => showPassed || g.severity !== "ok");
  return (
    <ol className="flex flex-col pb-3" data-testid="repair-results">
      {groups.map((g) => (
        <li key={g.severity} className="flex flex-col">
          <div className="sticky top-0 z-10 flex items-center gap-2 bg-bg/70 px-6 pt-4 pb-2 backdrop-blur-md">
            <span className={cn("text-micro font-semibold tracking-[0.06em] uppercase", TEXT_TONE[SEVERITY_TONE[g.severity]])}>{rt(`severity.${g.severity}`)}</span>
            <span className="font-mono text-micro text-text-3 tnum">{g.items.length}</span>
          </div>
          <ol className="flex flex-col">
            {g.items.map((r) => (
              <ResultRow key={r.id} result={r} onFix={onFix} busy={busy} />
            ))}
          </ol>
        </li>
      ))}
    </ol>
  );
}

function ResultRow({ result: r, onFix, busy }: { result: CheckResult; onFix(fixId: string, r: CheckResult): void; busy?: boolean }) {
  const { rt, tr, lang } = useRepairT();
  const [open, setOpen] = useState(false);
  const details = checkDetails(r, lang);
  const hasMore = r.evidence.length > 0 || details.length > 0 || r.fixes.length > 1;
  const fix = r.severity !== "ok" ? r.fixes[0] : undefined;
  return (
    <li data-check-id={r.id} data-severity={r.severity} className="border-b border-line/60 last:border-b-0">
      <div className="grid grid-cols-[20px_minmax(0,1fr)_auto] items-center gap-x-3 px-6 py-3 [&>span>svg]:size-[18px]">
        <span className="inline-flex">{ICON[r.severity]}</span>
        <button
          type="button"
          disabled={!hasMore}
          onClick={() => setOpen((v) => !v)}
          aria-expanded={hasMore ? open : undefined}
          className="flex min-w-0 cursor-pointer flex-col gap-0.5 text-start disabled:cursor-default"
        >
          <span className="flex min-w-0 items-center gap-2">
            <span className="truncate text-body font-medium text-text">{checkName(r.id, tr)}</span>
            {hasMore && (
              <ChevronDown className={cn("size-3.5 shrink-0 text-text-3 transition-transform duration-(--dur-fast)", open && "rotate-180")} aria-hidden />
            )}
          </span>
          <span className="truncate text-small text-text-2">{checkLine(r, tr)}</span>
        </button>
        {fix ? (
          <Button size="sm" variant="secondary" disabled={busy} onClick={() => onFix(fix, r)} data-fix-id={fix}>
            {rt(`fix.${fix}`, { defaultValue: fix })}
          </Button>
        ) : (
          <span />
        )}
      </div>
      {open && hasMore && (
        <div className="flex flex-col gap-2 px-6 pb-4 ps-[56px]">
          {details.map((d) => (
            <p key={d} className="text-small text-text-2">
              {d}
            </p>
          ))}
          {r.evidence.length > 0 && (
            <pre className="max-h-40 overflow-auto rounded-md border border-line bg-bg/40 px-3 py-2 font-mono text-micro whitespace-pre-wrap text-text-2" dir="ltr">
              {r.evidence.join("\n")}
            </pre>
          )}
          {r.fixes.length > 1 && (
            <div className="flex flex-wrap gap-2">
              {r.fixes.slice(1).map((f) => (
                <Button key={f} size="sm" variant="ghost" disabled={busy} onClick={() => onFix(f, r)} data-fix-id={f}>
                  {rt(`fix.${f}`, { defaultValue: f })}
                </Button>
              ))}
            </div>
          )}
        </div>
      )}
    </li>
  );
}
