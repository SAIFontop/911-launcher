import { Check, ChevronRight, CircleAlert, TriangleAlert } from "lucide-react";
import type { ReactNode } from "react";
import { cn } from "./cn";
import { Skeleton } from "./Surface";
import { LiveDot } from "./Tag";

export type PreflightLineStatus = "ok" | "warn" | "danger" | "pending" | "checking";

export interface PreflightLine {
  id: string;
  label: ReactNode;
  /** Short value at the end of the line, e.g. "b3258". */
  value?: ReactNode;
  status: PreflightLineStatus;
}

interface PreflightPanelProps {
  title: ReactNode;
  /** Tone of the header dot. */
  tone: "ok" | "warn" | "danger" | "busy";
  lines: PreflightLine[] | null;
  onSelect?: (id: string) => void;
  className?: string;
}

const ICON: Record<PreflightLineStatus, ReactNode> = {
  ok: <Check className="text-ok" strokeWidth={2.25} />,
  warn: <TriangleAlert className="text-warn" strokeWidth={1.75} />,
  danger: <CircleAlert className="text-danger" strokeWidth={1.75} />,
  pending: <span className="block size-1.5 rounded-full bg-text-3" />,
  checking: <LiveDot tone="blue" />,
};

/** READY panel (DESIGN.md §8): glass, 4–5 lines, each opens details. */
export function PreflightPanel({ title, tone, lines, onSelect, className }: PreflightPanelProps) {
  return (
    <section className={cn("glass flex w-[264px] flex-col rounded-lg p-2", className)}>
      <header className="flex items-center gap-2 px-3 pt-2 pb-2.5">
        <LiveDot tone={tone === "busy" ? "blue" : tone} pulse={tone === "busy"} />
        <h3 className="font-display text-body font-bold tracking-[0.12em] text-text uppercase">{title}</h3>
      </header>
      <ul className="flex flex-col">
        {lines === null
          ? Array.from({ length: 5 }, (_, i) => (
              <li key={i} className="flex h-9 items-center gap-3 px-3">
                <Skeleton className="size-4" rounded="sm" />
                <Skeleton className="h-3 flex-1" rounded="sm" />
              </li>
            ))
          : lines.map((l) => (
              <li key={l.id}>
                <button
                  type="button"
                  onClick={() => onSelect?.(l.id)}
                  className={cn(
                    "group flex h-9 w-full cursor-pointer items-center gap-3 rounded-md px-3 text-start",
                    "transition-colors duration-(--dur-fast) ease-launch hover:bg-hover",
                  )}
                >
                  <span className="inline-flex size-4 items-center justify-center [&_svg]:size-4">{ICON[l.status]}</span>
                  <span className={cn("flex-1 text-body font-medium", l.status === "pending" ? "text-text-3" : "text-text")}>
                    {l.label}
                  </span>
                  {l.value != null && <span className="font-mono text-small text-text-2 tnum">{l.value}</span>}
                  <ChevronRight
                    className="size-3.5 text-text-3 opacity-0 transition-opacity duration-(--dur-fast) group-hover:opacity-100 rtl:rotate-180"
                    strokeWidth={1.75}
                  />
                </button>
              </li>
            ))}
      </ul>
    </section>
  );
}
