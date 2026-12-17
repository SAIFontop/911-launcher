import { Plus } from "lucide-react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { ServerSummary } from "@/lib/models";
import { displayName, pingLevel } from "@/lib/format";
import { cn } from "./cn";
import { ServerArt } from "./ServerArt";
import { LiveDot } from "./Tag";

interface ServerCardProps {
  entry: ServerSummary;
  size?: "favorite" | "large";
  selected?: boolean;
  onSelect?: () => void;
  className?: string;
}

const PING_TEXT = { ok: "text-ok", warn: "text-warn", danger: "text-danger", unknown: "text-text-3" } as const;

/** Banner card. `favorite` = 240 × 120 (DESIGN.md §8); `large` = server grid. */
export function ServerCard({ entry, size = "favorite", selected, onSelect, className }: ServerCardProps) {
  const { t } = useTranslation();
  const s = entry.server;
  const full = s.clients >= s.max_clients;
  return (
    <button
      type="button"
      onClick={onSelect}
      aria-pressed={selected}
      data-selected={selected || undefined}
      className={cn(
        "group relative isolate shrink-0 cursor-pointer overflow-hidden text-start",
        size === "favorite" ? "h-[120px] w-[240px] rounded-lg" : "h-[180px] w-full rounded-xl",
        "border transition-[border-color,box-shadow,transform] duration-(--dur-base) ease-launch",
        selected
          ? "border-accent shadow-ring-accent"
          : "border-line hover:-translate-y-0.5 hover:border-line-strong",
        className,
      )}
    >
      <ServerArt
        seed={s.key}
        color={entry.color}
        bannerUrl={s.banner_url}
        compact={size === "favorite"}
        className="-z-10 transition-transform duration-(--dur-slow) ease-launch group-hover:scale-[1.04]"
      />
      <div className="absolute inset-0 -z-10 bg-linear-to-t from-bg via-bg/50 to-bg/5" />
      {selected && <div className="absolute inset-x-0 top-0 h-0.5 bg-accent shadow-[0_0_12px_var(--color-accent)]" />}
      <div className={cn("flex h-full flex-col justify-end gap-1", size === "favorite" ? "p-3" : "p-5")}>
        <span
          className={cn(
            "truncate font-display font-semibold tracking-[0.02em] text-text uppercase",
            size === "favorite" ? "text-body" : "text-h2",
          )}
        >
          {displayName(s)}
        </span>
        <span className="flex items-center gap-2 text-small text-text-2">
          <LiveDot tone={full ? "warn" : "ok"} pulse={false} className="size-1.5" />
          <span className="font-mono tnum">
            {s.clients}
            <span className="text-text-3">/{s.max_clients}</span>
          </span>
          {entry.ping_ms != null && (
            <span className="ms-auto">
              <span className={cn("font-mono tnum", PING_TEXT[pingLevel(entry.ping_ms)])}>{t("play.ping", { ms: entry.ping_ms })}</span>
            </span>
          )}
        </span>
      </div>
    </button>
  );
}

/** Dashed "+ Add" tile at the end of a strip. */
export function AddCard({ label, onClick, icon }: { label: string; onClick?: () => void; icon?: ReactNode }) {
  return (
    <button
      type="button"
      onClick={onClick}
      className={cn(
        "flex h-[120px] w-[160px] shrink-0 cursor-pointer flex-col items-center justify-center gap-2 rounded-lg",
        "border border-dashed border-line-strong text-text-2",
        "transition-[border-color,color,background-color] duration-(--dur-base) ease-launch hover:border-text-3 hover:bg-hover hover:text-text",
      )}
    >
      <span className="inline-flex size-9 items-center justify-center rounded-full border border-line-strong">
        {icon ?? <Plus size={18} strokeWidth={1.75} />}
      </span>
      <span className="text-small font-medium">{label}</span>
    </button>
  );
}
