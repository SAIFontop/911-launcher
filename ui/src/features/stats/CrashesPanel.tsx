import { ShieldCheck } from "lucide-react";
import { useState } from "react";
import { Panel, SectionLabel, Skeleton, Tabs, Tag, cn } from "@/design";
import { useProfileName } from "@/design";
import { useProfiles } from "@/lib/data";
import type { BuildAgg, CrashesBreakdown, Factor, FactorRow } from "./ipc.gen";
import type { ServerArtInfo } from "./source";
import { baselineRate, formatDuration, formatRate, isAbove } from "./format";
import { useStatsT } from "./strings";

export const FACTORS: Factor[] = ["server", "profile", "mod", "build"];

interface Row {
  key: string;
  label: string;
  crashes: number;
  rate: number;
  sub: string;
  above: boolean;
}

/** Crashes per server, profile, mod and build (SYSTEM.md 2.7), each against the usual rate. */
export function CrashesPanel({
  breakdown,
  builds,
  sessions,
  art,
  loading,
}: {
  breakdown: CrashesBreakdown | undefined;
  builds: BuildAgg[] | undefined;
  /** Sessions in the window: the baseline's denominator. */
  sessions: number;
  art: Map<string, ServerArtInfo>;
  loading: boolean;
}) {
  const { st, tr } = useStatsT();
  const [factor, setFactor] = useState<Factor>("server");
  const profiles = useProfiles();
  const profileName = useProfileName();
  const baseline = baselineRate(breakdown?.in_sessions ?? 0, sessions);

  const fromFactor = (r: FactorRow): Row => ({
    key: r.value,
    label:
      r.factor === "server"
        ? (r.label ?? art.get(r.value)?.name ?? r.value)
        : r.factor === "profile"
          ? (() => {
              const p = profiles.data?.find((x) => x.id === r.value);
              return p ? profileName(p) : r.value;
            })()
          : r.value,
    crashes: r.crashes,
    rate: r.rate ?? 0,
    sub: st("crashes.rate", { rate: formatRate(r.rate ?? 0) }),
    above: isAbove(r, baseline),
  });

  const rows: Row[] = !breakdown
    ? []
    : factor === "server"
      ? breakdown.by_server.map(fromFactor)
      : factor === "profile"
        ? breakdown.by_profile.map(fromFactor)
        : factor === "mod"
          ? breakdown.by_mod.map(fromFactor)
          : (builds ?? []).map((b) => {
              const rate = b.sessions > 0 ? b.crashes / b.sessions : b.crashes;
              return {
                key: String(b.build ?? "?"),
                label: b.build != null ? `b${b.build}` : "—",
                crashes: b.crashes,
                rate,
                sub: st("crashes.builds", { time: formatDuration(b.play_s, tr) }),
                above: isAbove({ factor: "build", value: "", label: null, crashes: b.crashes, sessions: b.sessions, rate }, baseline),
              };
            });
  const max = Math.max(...rows.map((r) => r.rate), baseline, 0.0001);

  return (
    <Panel className="flex h-[268px] min-w-0 flex-col" data-testid="stats-crashes">
      <div className="flex h-12 shrink-0 items-center gap-3 px-5">
        <SectionLabel className="flex-1">{st("crashes.title")}</SectionLabel>
        {breakdown && <span className="text-small text-text-3 tnum">{st("crashes.count", { count: breakdown.total })}</span>}
      </div>
      <Tabs value={factor} onValueChange={(v) => setFactor(v as Factor)} items={FACTORS.map((f) => ({ value: f, label: st(`crashes.by.${f}`) }))} className="px-3" />
      <div className="min-h-0 flex-1 overflow-y-auto px-5 py-2">
        {loading && !breakdown ? (
          <div className="flex flex-col gap-3 pt-2">
            {[0, 1, 2].map((i) => (
              <Skeleton key={i} className="h-8" />
            ))}
          </div>
        ) : breakdown?.total === 0 && factor !== "build" ? (
          <div className="flex h-full flex-col items-center justify-center gap-2 text-text-3">
            <ShieldCheck size={20} strokeWidth={1.75} className="text-ok" />
            <span className="text-small">{st("crashes.none")}</span>
          </div>
        ) : rows.length === 0 ? (
          <div className="flex h-full items-center justify-center text-small text-text-3">{st("crashes.noData")}</div>
        ) : (
          <ul className="flex flex-col">
            {rows.map((r) => (
              <li key={r.key} className="flex flex-col gap-1.5 border-b border-line py-2.5 last:border-b-0">
                <div className="flex items-center gap-2">
                  <span className={cn("min-w-0 flex-1 truncate text-body text-text", r.key === r.label && "font-mono text-small")}>{r.label}</span>
                  {r.above && <Tag tone="warn">{st("crashes.above")}</Tag>}
                  <span className="shrink-0 text-small text-text-2 tnum">{st("crashes.count", { count: r.crashes })}</span>
                </div>
                <div className="flex items-center gap-3">
                  <div className="relative h-1 flex-1 overflow-hidden rounded-full bg-hover">
                    <div
                      className={cn("absolute inset-y-0 start-0 rounded-full", r.above ? "bg-warn" : r.crashes > 0 ? "bg-siren-red/70" : "bg-ok/50")}
                      style={{ width: `${Math.max(r.crashes > 0 ? 3 : 0, (r.rate / max) * 100)}%` }}
                    />
                    {baseline > 0 && <div className="absolute inset-y-0 w-px bg-text-3" style={{ insetInlineStart: `${(baseline / max) * 100}%` }} />}
                  </div>
                  <span className="w-36 shrink-0 truncate text-end text-small text-text-3">{r.sub}</span>
                </div>
              </li>
            ))}
          </ul>
        )}
      </div>
    </Panel>
  );
}
