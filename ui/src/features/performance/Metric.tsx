import type { ReactNode } from "react";
import { cn } from "@/design";

/** Big number with a micro label (DESIGN.md §4: numbers in JetBrains Mono, tabular). */
export function Metric({
  label,
  value,
  unit,
  size = "lg",
  tone,
  sub,
  className,
}: {
  label: ReactNode;
  value: ReactNode;
  unit?: ReactNode;
  size?: "hero" | "lg" | "md" | "sm";
  tone?: "accent" | "ok" | "warn" | "danger" | "muted";
  sub?: ReactNode;
  className?: string;
}) {
  return (
    <div className={cn("flex min-w-0 flex-col gap-1", className)}>
      <span className="text-micro font-semibold tracking-[0.06em] text-text-2 uppercase">{label}</span>
      <span className="flex items-baseline gap-1.5">
        <span
          className={cn(
            "font-mono font-medium tnum text-text",
            size === "hero" && "text-display leading-none",
            size === "lg" && "text-h1",
            size === "md" && "text-h2",
            size === "sm" && "text-body",
            tone === "accent" && "text-accent [text-shadow:0_0_24px_var(--color-accent-glow)]",
            tone === "ok" && "text-ok",
            tone === "warn" && "text-warn",
            tone === "danger" && "text-danger",
            tone === "muted" && "text-text-2",
          )}
        >
          {value}
        </span>
        {unit && <span className="font-mono text-small text-text-3">{unit}</span>}
      </span>
      {sub && <span className="truncate text-small text-text-3">{sub}</span>}
    </div>
  );
}

/** Thin bar: share of a budget, coloured by how close it is. */
export function Meter({ pct, className }: { pct: number | null | undefined; className?: string }) {
  const v = Math.max(0, Math.min(100, pct ?? 0));
  const tone = v >= 90 ? "bg-danger" : v >= 75 ? "bg-warn" : "bg-ok";
  return (
    <div className={cn("h-1.5 w-full overflow-hidden rounded-full bg-hover", className)}>
      <div className={cn("h-full rounded-full transition-[width] duration-(--dur-slow) ease-launch", tone)} style={{ width: `${v}%` }} />
    </div>
  );
}
