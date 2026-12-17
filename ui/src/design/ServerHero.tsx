import { Clock, Layers } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { ServerSummary } from "@/lib/models";
import { displayName, pingLevel, withAlpha } from "@/lib/format";
import { cn } from "./cn";
import { ServerArt } from "./ServerArt";
import { LiveDot, Tag, type Tone } from "./Tag";
import { dur, ease } from "./motion";

const PING_TONE: Record<ReturnType<typeof pingLevel>, Tone> = { ok: "ok", warn: "warn", danger: "danger", unknown: "neutral" };

/** Full-bleed background: server art + the --bg gradients (DESIGN.md §8). */
export function HeroBackdrop({ entry }: { entry: ServerSummary }) {
  return (
    <div className="pointer-events-none absolute inset-0 overflow-hidden">
      <AnimatePresence initial={false}>
        <motion.div
          key={entry.server.key}
          className="absolute inset-0"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          // Server switch cross-fade is 600ms by spec (DESIGN.md §6).
          transition={{ duration: 0.6, ease }}
        >
          <ServerArt seed={entry.server.key} color={entry.color} bannerUrl={entry.server.banner_url} kenBurns />
        </motion.div>
      </AnimatePresence>
      {/* bottom → top */}
      <div className="absolute inset-0 bg-linear-to-t from-bg via-bg/55 to-transparent" />
      {/* text side */}
      <div className="absolute inset-0 bg-linear-to-r from-bg/90 via-bg/35 to-transparent rtl:bg-linear-to-l" />
      {/* top fade under the title bar */}
      <div className="absolute inset-x-0 top-0 h-24 bg-linear-to-b from-bg/70 to-transparent" />
    </div>
  );
}

/** Server name revealed letter by letter, quickly, with a glow in the server colour. */
export function HeroName({ name, color }: { name: string; color: string }) {
  // Arabic script must stay joined, so it animates word by word instead.
  const rtlName = /[\u0590-\u08FF]/.test(name);
  const letters = rtlName ? name.split(/(\s+)/) : Array.from(name);
  // Whole reveal (stagger + one letter) stays under 450ms (DESIGN.md §2).
  const step = Math.min(0.022, 0.2 / Math.max(1, letters.length));
  return (
    <div className="relative">
      <div
        aria-hidden
        className="absolute -inset-x-10 -inset-y-6 rounded-full blur-3xl"
        style={{ background: `radial-gradient(closest-side, ${withAlpha(color, 0.38)}, transparent)` }}
      />
      <h1
        aria-label={name}
        className="relative font-display text-display font-bold tracking-[0.02em] text-text uppercase"
        style={{ textShadow: `0 0 32px ${withAlpha(color, 0.55)}, 0 0 2px ${withAlpha(color, 0.4)}` }}
      >
        <AnimatePresence mode="wait" initial={false}>
          <motion.span key={name} dir={rtlName ? "rtl" : "ltr"} className="inline-block" exit={{ opacity: 0, transition: { duration: dur.fast } }}>
            {letters.map((ch, i) => (
              <motion.span
                key={i}
                aria-hidden
                className="inline-block whitespace-pre"
                initial={{ opacity: 0, y: 10, filter: "blur(6px)" }}
                animate={{ opacity: 1, y: 0, filter: "blur(0px)" }}
                transition={{ duration: dur.base, ease, delay: i * step }}
              >
                {ch}
              </motion.span>
            ))}
          </motion.span>
        </AnimatePresence>
      </h1>
    </div>
  );
}

interface ServerHeroProps {
  entry: ServerSummary;
  /** PLAY row under the name. */
  actions?: ReactNode;
  className?: string;
}

/** Status tags, display-size name with glow, tag line, and the action row. */
export function ServerHero({ entry, actions, className }: ServerHeroProps) {
  const { t } = useTranslation();
  const s = entry.server;
  const full = s.clients >= s.max_clients;
  const name = displayName(s);
  return (
    <div className={cn("flex flex-col gap-5", className)}>
      <div className="flex flex-wrap items-center gap-2">
        <Tag tone={full ? "warn" : "ok"} className="font-display font-semibold tracking-[0.1em] uppercase">
          <LiveDot tone={full ? "warn" : "ok"} />
          {full ? t("play.full") : t("play.live")}
        </Tag>
        <Tag mono>
          <span className="text-text">{s.clients}</span>
          <span className="text-text-3">/ {s.max_clients}</span>
        </Tag>
        <Tag mono tone={PING_TONE[pingLevel(entry.ping_ms)]} icon={<Clock strokeWidth={1.75} />}>
          {entry.ping_ms == null ? "—" : t("play.ping", { ms: entry.ping_ms })}
        </Tag>
        {s.country && <Tag mono>{s.country}</Tag>}
        {s.framework !== "Unknown" && <Tag icon={<Layers strokeWidth={1.75} />}>{s.framework}</Tag>}
      </div>

      <div className="flex flex-col gap-2">
        <HeroName name={name} color={entry.color} />
        <p className="text-body text-text-2">
          {s.tags.slice(0, 4).map((tag, i) => (
            <span key={tag}>
              {i > 0 && <span className="mx-2 text-text-3">·</span>}
              {tag}
            </span>
          ))}
        </p>
      </div>

      {actions && <div className="mt-2 flex items-center gap-4">{actions}</div>}
    </div>
  );
}
