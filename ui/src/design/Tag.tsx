import type { HTMLAttributes, ReactNode } from "react";
import { cn } from "./cn";

export type Tone = "neutral" | "ok" | "warn" | "danger" | "blue" | "accent";

const TONE_TEXT: Record<Tone, string> = {
  neutral: "text-text-2",
  ok: "text-ok",
  warn: "text-warn",
  danger: "text-danger",
  blue: "text-siren-blue",
  accent: "text-accent",
};

const TONE_DOT: Record<Tone, string> = {
  neutral: "bg-text-3",
  ok: "bg-ok",
  warn: "bg-warn",
  danger: "bg-danger",
  blue: "bg-siren-blue",
  accent: "bg-accent",
};

interface TagProps extends HTMLAttributes<HTMLSpanElement> {
  tone?: Tone;
  icon?: ReactNode;
  mono?: boolean;
}

/** Small glass label (status line, server tags). */
export function Tag({ tone = "neutral", icon, mono, className, children, ...rest }: TagProps) {
  return (
    <span
      className={cn(
        "glass inline-flex h-7 items-center gap-1.5 rounded-sm px-2.5 text-small font-medium whitespace-nowrap",
        "[&_svg]:size-3.5 [&_svg]:shrink-0",
        mono && "font-mono tnum",
        TONE_TEXT[tone],
        tone === "neutral" && "text-text",
        className,
      )}
      {...rest}
    >
      {icon && <span className={cn("inline-flex", TONE_TEXT[tone])}>{icon}</span>}
      {children}
    </span>
  );
}

/** Pulsing green dot — "this is live" (DESIGN.md §6, pulse every 2s). */
export function LiveDot({ tone = "ok", pulse = true, className }: { tone?: Tone; pulse?: boolean; className?: string }) {
  return (
    <span
      aria-hidden
      className={cn("inline-block size-2 shrink-0 rounded-full", TONE_DOT[tone], pulse && "animate-live-pulse", className)}
    />
  );
}

interface StatusPillProps {
  tone: Tone;
  children: ReactNode;
  pulse?: boolean;
  className?: string;
}

/** Dot + word status, e.g. "● Online", "● Outdated". */
export function StatusPill({ tone, children, pulse, className }: StatusPillProps) {
  return (
    <span
      className={cn(
        "inline-flex h-6 items-center gap-2 rounded-full border border-line bg-glass px-2.5 text-small font-medium",
        TONE_TEXT[tone],
        className,
      )}
    >
      <LiveDot tone={tone} pulse={pulse} />
      {children}
    </span>
  );
}

export function Kbd({ children, className }: { children: ReactNode; className?: string }) {
  return (
    <kbd
      className={cn(
        "inline-flex h-5 min-w-5 items-center justify-center rounded-[4px] border border-line-strong bg-hover px-1.5 font-mono text-micro text-text-2",
        className,
      )}
    >
      {children}
    </kbd>
  );
}

/** Small uppercase label that sits above a section, with an optional trailing rule. */
export function SectionLabel({
  children,
  rule = false,
  className,
  trailing,
}: {
  children: ReactNode;
  rule?: boolean;
  className?: string;
  trailing?: ReactNode;
}) {
  return (
    <div className={cn("flex items-center gap-3", className)}>
      <span className="text-micro font-semibold tracking-[0.06em] text-text-2 uppercase">{children}</span>
      {rule && <span className="h-px flex-1 bg-linear-to-r from-line-strong to-transparent rtl:bg-linear-to-l" />}
      {trailing}
    </div>
  );
}
