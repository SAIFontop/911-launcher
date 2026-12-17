import type { ReactNode } from "react";
import { cn } from "./cn";

interface EmptyStateProps {
  /** Lucide icon drawn inside the line illustration. */
  icon: ReactNode;
  title: ReactNode;
  line?: ReactNode;
  action?: ReactNode;
  className?: string;
}

/** Simple line drawing + one line + one button (DESIGN.md §10). */
export function EmptyState({ icon, title, line, action, className }: EmptyStateProps) {
  return (
    <div className={cn("flex flex-col items-center justify-center gap-5 px-8 py-12 text-center", className)}>
      <div className="relative size-[132px]">
        <svg viewBox="0 0 132 132" className="absolute inset-0 size-full" fill="none" aria-hidden>
          <circle cx="66" cy="66" r="64" stroke="var(--color-line-strong)" strokeWidth="1" strokeDasharray="2 6" />
          <circle cx="66" cy="66" r="46" stroke="var(--color-line-strong)" strokeWidth="1" />
          <circle cx="66" cy="66" r="28" stroke="var(--color-line)" strokeWidth="1" />
          <path d="M66 0v12M66 120v12M0 66h12M120 66h12" stroke="var(--color-line-strong)" strokeWidth="1" />
          <path d="M66 20a46 46 0 0 1 46 46" stroke="var(--color-accent)" strokeWidth="1.5" strokeLinecap="round" opacity="0.8" />
          <circle cx="112" cy="66" r="3" fill="var(--color-accent)" />
          <circle cx="24" cy="94" r="2" fill="var(--color-siren-blue)" />
        </svg>
        <div className="absolute inset-0 flex items-center justify-center text-text-2 [&_svg]:size-7 [&_svg]:stroke-[1.5]">{icon}</div>
      </div>
      <div className="flex max-w-sm flex-col gap-1.5">
        <h3 className="text-h2 font-semibold text-text">{title}</h3>
        {line && <p className="text-body text-text-2">{line}</p>}
      </div>
      {action}
    </div>
  );
}
