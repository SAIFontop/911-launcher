import familyLogo from "@/assets/911-family.png";
import { cn } from "./cn";

/**
 * Siren Edge (DESIGN.md §3): red from the left, blue from the right,
 * 6–10% opacity, slow 8s cycle. Play screen only.
 */
export function SirenEdge({ className }: { className?: string }) {
  return (
    <div aria-hidden className={cn("pointer-events-none absolute inset-0 z-[1] overflow-hidden", className)}>
      <div className="absolute inset-y-0 left-0 w-[38%] animate-siren-red bg-[radial-gradient(ellipse_at_left,var(--color-siren-red)_0%,transparent_68%)] mix-blend-screen" />
      <div className="absolute inset-y-0 right-0 w-[38%] animate-siren-blue bg-[radial-gradient(ellipse_at_right,var(--color-siren-blue)_0%,transparent_68%)] mix-blend-screen" />
      <div className="absolute inset-y-0 left-0 w-px animate-siren-red bg-siren-red" />
      <div className="absolute inset-y-0 right-0 w-px animate-siren-blue bg-siren-blue" />
    </div>
  );
}

/** 911 Family logo (discord.gg/c91): rail, About, app icon. */
export function Emblem({ className }: { className?: string }) {
  return <img src={familyLogo} alt="" aria-hidden draggable={false} className={cn("size-8 rounded-full select-none", className)} />;
}

/** Discord glyph (Simple Icons, CC0), for links to the community server. */
export function DiscordIcon({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 24 24" fill="currentColor" className={cn("size-5", className)} aria-hidden>
      <path d="M20.317 4.37a19.79 19.79 0 0 0-4.885-1.515.074.074 0 0 0-.079.037c-.21.375-.444.865-.608 1.25a18.27 18.27 0 0 0-5.487 0 12.64 12.64 0 0 0-.617-1.25.077.077 0 0 0-.079-.037A19.74 19.74 0 0 0 3.677 4.37a.07.07 0 0 0-.032.028C.533 9.046-.32 13.58.099 18.058a.082.082 0 0 0 .031.056 19.9 19.9 0 0 0 5.993 3.03.078.078 0 0 0 .084-.028c.462-.63.874-1.295 1.226-1.994a.076.076 0 0 0-.041-.106 13.1 13.1 0 0 1-1.872-.892.077.077 0 0 1-.008-.128c.126-.094.252-.192.372-.291a.074.074 0 0 1 .078-.011c3.928 1.793 8.18 1.793 12.061 0a.074.074 0 0 1 .079.01c.12.098.246.198.373.292a.077.077 0 0 1-.007.128 12.3 12.3 0 0 1-1.873.891.077.077 0 0 0-.041.107c.36.698.772 1.363 1.225 1.993a.076.076 0 0 0 .084.029 19.84 19.84 0 0 0 6.002-3.03.077.077 0 0 0 .032-.055c.5-5.177-.838-9.674-3.549-13.66a.061.061 0 0 0-.031-.029ZM8.02 15.331c-1.182 0-2.157-1.086-2.157-2.419 0-1.333.956-2.419 2.157-2.419 1.211 0 2.176 1.095 2.157 2.419 0 1.333-.956 2.419-2.157 2.419Zm7.975 0c-1.183 0-2.157-1.086-2.157-2.419 0-1.333.955-2.419 2.157-2.419 1.21 0 2.176 1.095 2.157 2.419 0 1.333-.946 2.419-2.157 2.419Z" />
    </svg>
  );
}

/** "911" wordmark in Chakra Petch. */
export function Wordmark({ suffix, className }: { suffix?: string; className?: string }) {
  return (
    <span className={cn("inline-flex items-baseline gap-1.5 font-display leading-none select-none", className)}>
      <span className="text-[17px] font-bold tracking-[0.04em] text-text">911</span>
      {suffix && <span className="text-micro font-semibold tracking-[0.18em] text-text-3 uppercase">{suffix}</span>}
    </span>
  );
}
