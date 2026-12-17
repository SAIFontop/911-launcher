import { Play } from "lucide-react";
import { motion } from "motion/react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { formatElapsed } from "@/lib/format";
import { cn } from "./cn";
import { LiveDot } from "./Tag";
import { dur, ease } from "./motion";

export type PlayButtonState = "ready" | "checking" | "applying" | "launching" | "running";

interface PlayButtonProps {
  state: PlayButtonState;
  /** 0…1 while checking / applying / launching. */
  progress?: number;
  /** Short label of the step in progress, e.g. "Build". */
  stepLabel?: string;
  /** Epoch ms the game started (running state). */
  runningSince?: number | null;
  onPlay?: () => void;
  disabled?: boolean;
  className?: string;
}

/**
 * The one red button (DESIGN.md §8): 220 × 64, Chakra Petch, play icon.
 * During preflight it becomes a progress bar inside the button.
 */
export function PlayButton({ state, progress = 0, stepLabel, runningSince, onPlay, disabled, className }: PlayButtonProps) {
  const { t } = useTranslation();
  const busy = state === "checking" || state === "applying" || state === "launching";
  const [now, setNow] = useState(() => Date.now());

  useEffect(() => {
    if (state !== "running") return;
    const id = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(id);
  }, [state]);

  const label =
    state === "ready"
      ? t("play.button.play")
      : state === "running"
        ? t("play.button.running")
        : t(`play.button.${state}`);

  return (
    <button
      type="button"
      data-play-state={state}
      onClick={state === "ready" ? onPlay : undefined}
      disabled={disabled}
      aria-busy={busy}
      aria-live="polite"
      className={cn(
        "group relative isolate flex h-16 w-[220px] shrink-0 items-center overflow-hidden rounded-md",
        "transition-[background-color,box-shadow,transform,border-color] duration-(--dur-base) ease-launch",
        state === "ready" &&
          "cursor-pointer bg-accent text-accent-ink shadow-[0_0_22px_var(--color-accent-glow),inset_0_1px_0_rgba(255,255,255,0.18)] hover:animate-breathe active:scale-[0.98]",
        busy && "cursor-progress border border-accent/50 bg-glass-strong text-text backdrop-blur-xl",
        state === "running" && "cursor-default border border-ok/35 bg-glass-strong text-text backdrop-blur-xl",
        "disabled:pointer-events-none disabled:opacity-40",
        className,
      )}
    >
      {/* sheen every 6s */}
      {state === "ready" && (
        <span
          aria-hidden
          className="pointer-events-none absolute inset-y-0 start-0 w-1/3 animate-sheen bg-linear-to-r from-transparent via-[rgba(255,255,255,0.28)] to-transparent"
        />
      )}

      {/* progress fill */}
      {busy && (
        <motion.span
          aria-hidden
          className="absolute inset-y-0 start-0 -z-10 bg-linear-to-r from-accent/30 to-accent/70 rtl:bg-linear-to-l"
          initial={false}
          animate={{ width: `${Math.max(4, progress * 100)}%` }}
          transition={{ duration: dur.slow, ease }}
        >
          <span className="absolute inset-y-0 end-0 w-0.5 bg-accent shadow-[0_0_14px_var(--color-accent)]" />
        </motion.span>
      )}

      <span className={cn("flex w-full min-w-0 items-center gap-3", state === "ready" ? "px-6" : "px-5")}>
        {state === "ready" && <Play className="size-6 fill-current" strokeWidth={1.75} />}
        {state === "running" && <LiveDot tone="ok" />}
        <span className="flex min-w-0 flex-1 flex-col items-start">
          <span
            className={cn(
              "font-display font-bold uppercase",
              state === "ready" ? "text-play" : "text-[15px] leading-5 tracking-[0.04em] whitespace-nowrap",
            )}
          >
            {label}
          </span>
          {busy && stepLabel && (
            <span className="flex min-w-0 items-center gap-2 text-small text-text-2">
              <span className="truncate">{stepLabel}</span>
              <span className="font-mono text-text-3 tnum">{Math.round(progress * 100)}%</span>
            </span>
          )}
          {state === "running" && runningSince != null && (
            <span className="font-mono text-small text-text-2 tnum">{formatElapsed(now - runningSince)}</span>
          )}
        </span>
      </span>
    </button>
  );
}
