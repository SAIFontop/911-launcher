import { cn } from "@/design";
import type { Progress } from "./source";
import { useRepairT } from "./strings";

interface ScanRingProps {
  scanning: boolean;
  progress: Progress | null;
  /** A scan finished before: the label says "Scan again". */
  scanned: boolean;
  size?: number;
  disabled?: boolean;
  onScan(): void;
}

/**
 * The screen's one main action (DESIGN.md §9 Repair): a big round Scan button whose ring fills
 * as checks finish (`repair://progress`). Before the first progress event the arc sweeps.
 */
export function ScanRing({ scanning, progress, scanned, size = 220, disabled, onScan }: ScanRingProps) {
  const { rt } = useRepairT();
  const stroke = 4;
  const r = size / 2 - stroke * 3;
  const c = 2 * Math.PI * r;
  const frac = scanning && progress && progress.total > 0 ? progress.done / progress.total : 0;
  const pct = Math.round(frac * 100);
  return (
    <button
      type="button"
      onClick={onScan}
      disabled={disabled || scanning}
      aria-busy={scanning}
      aria-label={scanning ? rt("scan.scanning") : scanned ? rt("scan.again") : rt("scan.start")}
      data-testid="scan-ring"
      style={{ width: size, height: size }}
      className={cn(
        "group relative inline-flex shrink-0 cursor-pointer items-center justify-center rounded-full outline-none",
        "focus-visible:shadow-ring-accent disabled:cursor-default",
      )}
    >
      <svg viewBox={`0 0 ${size} ${size}`} className="absolute inset-0 size-full -rotate-90 rtl:scale-y-[-1]" fill="none" aria-hidden>
        <circle cx={size / 2} cy={size / 2} r={size / 2 - 1} stroke="var(--color-line-strong)" strokeWidth="1" strokeDasharray="2 6" />
        <circle cx={size / 2} cy={size / 2} r={r} stroke="var(--color-line)" strokeWidth={stroke} />
        {scanning && progress ? (
          <circle
            cx={size / 2}
            cy={size / 2}
            r={r}
            stroke="var(--color-accent)"
            strokeWidth={stroke}
            strokeLinecap="round"
            strokeDasharray={c}
            strokeDashoffset={c * (1 - frac)}
            style={{ filter: "drop-shadow(0 0 6px var(--color-accent-glow))", transition: "stroke-dashoffset 240ms var(--ease-launch, ease-out)" }}
          />
        ) : scanning ? (
          <circle
            cx={size / 2}
            cy={size / 2}
            r={r}
            stroke="var(--color-accent)"
            strokeWidth={stroke}
            strokeLinecap="round"
            strokeDasharray={`${c * 0.18} ${c}`}
            className="origin-center animate-spin [animation-duration:1.4s]"
          />
        ) : null}
      </svg>
      <span
        className={cn(
          "relative flex flex-col items-center justify-center gap-1 rounded-full transition-[box-shadow,background-color,transform] duration-(--dur-base) ease-launch",
          scanning
            ? "glass text-text"
            : "bg-accent text-accent-ink shadow-[inset_0_1px_0_rgba(255,255,255,0.18)] group-hover:shadow-glow-accent group-active:scale-[0.98]",
        )}
        style={{ width: size - stroke * 10, height: size - stroke * 10 }}
      >
        {scanning ? (
          <>
            <span className="font-display text-h1 font-bold tnum" data-testid="scan-percent">
              {progress ? `${pct}%` : "…"}
            </span>
            <span className="text-micro font-semibold tracking-[0.06em] text-text-2 uppercase">{rt("scan.scanning")}</span>
            {progress && <span className="font-mono text-micro text-text-3 tnum">{rt("scan.progress", { done: progress.done, total: progress.total })}</span>}
          </>
        ) : (
          <span className={cn("px-4 text-center font-display font-bold tracking-[0.06em] uppercase", size >= 200 && !scanned ? "text-h1" : "text-h2")}>
            {scanned ? rt("scan.again") : rt("scan.start")}
          </span>
        )}
      </span>
    </button>
  );
}
