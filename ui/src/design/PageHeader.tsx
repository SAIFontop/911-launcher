import type { ReactNode } from "react";
import { cn } from "./cn";
import { ServerArt } from "./ServerArt";

interface PageHeaderProps {
  title: ReactNode;
  description: ReactNode;
  /** Page tools, placed at the inline end. */
  tools?: ReactNode;
  /** Art of the last selected server; heavily blurred and darkened. */
  art?: { seed: string; color: string; bannerUrl?: string | null } | null;
  icon?: ReactNode;
  className?: string;
}

/** Cinematic 160px page header (DESIGN.md §9). */
export function PageHeader({ title, description, tools, art, icon, className }: PageHeaderProps) {
  return (
    <header className={cn("relative isolate h-40 shrink-0 overflow-hidden", className)}>
      {art && (
        // Taller than the header so the lit horizon band sits inside it.
        <div className="absolute inset-x-[-40px] top-[-130px] -z-20 h-[600px] blur-2xl saturate-150">
          <ServerArt seed={art.seed} color={art.color} bannerUrl={art.bannerUrl} compact />
        </div>
      )}
      <div className="absolute inset-0 -z-10 bg-linear-to-t from-bg via-bg/45 to-transparent" />
      <div className="absolute inset-0 -z-10 bg-linear-to-r from-bg/70 via-bg/20 to-transparent rtl:bg-linear-to-l" />
      <div className="absolute inset-x-0 bottom-0 h-px bg-linear-to-r from-transparent via-line-strong to-transparent" />
      <div className="flex h-full items-end gap-6 px-10 pb-7">
        <div className="flex min-w-0 flex-1 items-center gap-4">
          {icon && (
            <span className="glass inline-flex size-12 shrink-0 items-center justify-center rounded-md text-text [&_svg]:size-[22px] [&_svg]:stroke-[1.75]">
              {icon}
            </span>
          )}
          <div className="flex min-w-0 flex-col gap-1">
            <h1 className="font-display text-h1 font-bold tracking-[0.02em] text-text uppercase">{title}</h1>
            <p className="truncate text-body text-text-2">{description}</p>
          </div>
        </div>
        {tools && <div className="flex shrink-0 items-center gap-2">{tools}</div>}
      </div>
    </header>
  );
}
