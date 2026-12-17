import { FolderSearch, ShieldCheck, TriangleAlert } from "lucide-react";
import { useState } from "react";
import { Button, EmptyState, LiveDot, PageHeader, Panel, SectionLabel, Select, Skeleton, StatusPill, Tag, cn } from "@/design";
import { useSelectedServer } from "@/app/useSelectedServer";
import { CrashReportDrawer } from "./CrashReportDrawer";
import { PatternLine } from "./PatternLine";
import { useCrashList, useCrashPatterns, useCrashStatus, useCrashUpdates } from "./hooks";
import type { CrashRange, CrashSummary, Pattern } from "./ipc.gen";
import { CONFIDENCES, CONFIDENCE_TONE, countByConfidence, crashTitle, formatDay, formatTime, groupByDay } from "./model";
import { useCrashT } from "./strings";

const RANGES: CrashRange[] = ["day", "week", "month", "quarter", "all"];

/** DESIGN.md §9 Crashes: a timeline; opening a crash shows its report (cause, evidence, fix, confidence). */
export function CrashesPage() {
  const { ct, t } = useCrashT();
  useCrashUpdates();
  const [range, setRange] = useState<CrashRange>("quarter");
  const [openId, setOpenId] = useState<string | null>(null);
  const status = useCrashStatus();
  const list = useCrashList(range);
  const patterns = useCrashPatterns();
  const { entry } = useSelectedServer();

  const crashes = list.data ?? [];
  const noFolder = status.data != null && !status.data.crashes_dir_found;

  return (
    <div className="flex h-full flex-col">
      <PageHeader
        icon={<TriangleAlert />}
        title={t("nav.crashes")}
        description={t("pages.crashes.description")}
        art={entry ? { seed: entry.server.key, color: entry.color, bannerUrl: entry.server.banner_url } : null}
        tools={
          <Select
            label={ct("range.label")}
            value={range}
            onValueChange={(v) => setRange(v as CrashRange)}
            options={RANGES.map((r) => ({ value: r, label: ct(`range.${r}`) }))}
          />
        }
      />
      <div className="flex min-h-0 flex-1 gap-5 px-10 pt-6 pb-8">
        <Panel className="flex min-h-0 min-w-0 flex-1 flex-col" data-testid="crash-timeline">
          <div className="flex h-14 shrink-0 items-center gap-3 border-b border-line px-6">
            <SectionLabel className="flex-1">{ct("timeline.title")}</SectionLabel>
            {list.isSuccess && crashes.length > 0 && (
              <span className="font-mono text-small text-text-3 tnum">{ct("timeline.count", { count: crashes.length })}</span>
            )}
          </div>
          <div className="min-h-0 flex-1 overflow-y-auto">
            {list.isLoading ? (
              <TimelineSkeleton />
            ) : list.isError ? (
              <EmptyState icon={<TriangleAlert />} title={ct("error.load")} line={String(list.error)} />
            ) : crashes.length === 0 ? (
              noFolder ? (
                <EmptyState icon={<FolderSearch />} title={ct("empty.noFolderTitle")} line={ct("empty.noFolderLine")} />
              ) : (
                <EmptyState
                  icon={<ShieldCheck />}
                  title={ct("empty.title")}
                  line={ct("empty.line")}
                  action={
                    range !== "all" ? (
                      <Button variant="secondary" onClick={() => setRange("all")}>
                        {ct("empty.wider")}
                      </Button>
                    ) : undefined
                  }
                />
              )
            ) : (
              <Timeline crashes={crashes} onOpen={setOpenId} />
            )}
          </div>
        </Panel>
        <aside className="flex w-72 shrink-0 flex-col gap-4">
          <Overview crashes={crashes} loading={list.isLoading} />
          <Patterns patterns={patterns.data ?? []} />
        </aside>
      </div>
      <CrashReportDrawer id={openId} onClose={() => setOpenId(null)} />
    </div>
  );
}

function Timeline({ crashes, onOpen }: { crashes: CrashSummary[]; onOpen(id: string): void }) {
  const { ct, lang } = useCrashT();
  return (
    <ol className="flex flex-col pb-4">
      {groupByDay(crashes).map((g) => {
        const day = g.key === "unknown" ? null : formatDay(g.at, lang);
        return (
          <li key={g.key} className="flex flex-col">
            <div className="sticky top-0 z-10 bg-bg/70 px-6 pt-4 pb-2 backdrop-blur-md">
              <span className="text-micro font-semibold tracking-[0.06em] text-text-3 uppercase">
                {day === "today" || day === "yesterday" ? ct(`timeline.${day}`) : (day ?? ct("report.none"))}
              </span>
            </div>
            <ol className="flex flex-col">
              {g.items.map((c, i) => (
                <TimelineRow key={c.id} crash={c} first={i === 0} last={i === g.items.length - 1} onOpen={onOpen} />
              ))}
            </ol>
          </li>
        );
      })}
    </ol>
  );
}

function TimelineRow({ crash, first, last, onOpen }: { crash: CrashSummary; first: boolean; last: boolean; onOpen(id: string): void }) {
  const { ct, tr, lang } = useCrashT();
  const tone = CONFIDENCE_TONE[crash.confidence];
  return (
    <li>
      <button
        type="button"
        onClick={() => onOpen(crash.id)}
        data-crash-id={crash.id}
        data-confidence={crash.confidence}
        className={cn(
          "group grid w-full cursor-pointer grid-cols-[52px_20px_minmax(0,1fr)_auto] items-center gap-x-3 px-6 text-start",
          "transition-colors duration-(--dur-fast) ease-launch hover:bg-hover focus-visible:bg-hover focus-visible:outline-none",
        )}
      >
        <span className="font-mono text-small text-text-2 tnum">{formatTime(crash.at, lang)}</span>
        <span className="relative flex h-full min-h-16 items-center justify-center">
          <span className={cn("absolute start-1/2 w-px -translate-x-1/2 bg-line-strong rtl:translate-x-1/2", first ? "top-1/2" : "top-0", last ? "bottom-1/2" : "bottom-0")} />
          <LiveDot tone={tone} pulse={false} className={cn("relative size-2.5 ring-4 ring-bg", crash.confidence === "confirmed" && "shadow-glow-accent")} />
        </span>
        <span className="flex min-w-0 flex-col gap-1 py-3">
          <span className="truncate text-body font-medium text-text">{crashTitle(crash, lang, tr)}</span>
          <span className="flex min-w-0 items-center gap-2 text-small text-text-3">
            <span className="truncate font-mono" dir="ltr">
              {crash.module ?? crash.exception_code}
              {crash.offset ? `+${crash.offset}` : ""}
            </span>
            <span aria-hidden>·</span>
            <span className="truncate">{crash.server_name ?? ct("timeline.noServer")}</span>
          </span>
        </span>
        <span className="flex items-center gap-2">
          {crash.same_signature > 0 && (
            <Tag mono className="h-6">
              {ct("timeline.same", { count: crash.same_signature + 1 })}
            </Tag>
          )}
          <StatusPill tone={tone} className="min-w-24 justify-center">
            {ct(`confidence.${crash.confidence}`)}
          </StatusPill>
        </span>
      </button>
    </li>
  );
}

function TimelineSkeleton() {
  return (
    <div className="flex flex-col gap-3 px-6 pt-6">
      {[0, 1, 2, 3].map((i) => (
        <div key={i} className="flex items-center gap-4">
          <Skeleton className="h-4 w-10" />
          <Skeleton className="size-2.5" rounded="full" />
          <div className="flex flex-1 flex-col gap-2">
            <Skeleton className="h-4 w-2/3" />
            <Skeleton className="h-3 w-1/3" />
          </div>
          <Skeleton className="h-6 w-24" rounded="full" />
        </div>
      ))}
    </div>
  );
}

function Overview({ crashes, loading }: { crashes: CrashSummary[]; loading: boolean }) {
  const { ct } = useCrashT();
  const status = useCrashStatus().data;
  const counts = countByConfidence(crashes);
  const state = !status
    ? null
    : !status.crashes_dir_found
      ? { tone: "warn" as const, text: ct("status.notFound"), pulse: false }
      : !status.initial_scan_done
        ? { tone: "blue" as const, text: ct("status.scanning"), pulse: true }
        : { tone: "ok" as const, text: ct("status.watching"), pulse: true };
  return (
    <Panel className="flex flex-col gap-4 p-5">
      <SectionLabel>{ct("side.overview")}</SectionLabel>
      {state && (
        <span className="flex items-center gap-2 text-small text-text-2">
          <LiveDot tone={state.tone} pulse={state.pulse} />
          {state.text}
        </span>
      )}
      {status?.kb_error && <span className="text-small text-warn">{ct("status.kbError")}</span>}
      <div className="flex flex-col gap-2">
        <span className="text-micro font-semibold tracking-[0.06em] text-text-3 uppercase">{ct("side.byConfidence")}</span>
        {CONFIDENCES.map((c) => (
          <div key={c} className="flex items-center gap-3">
            <LiveDot tone={CONFIDENCE_TONE[c]} pulse={false} />
            <span className="flex-1 text-body text-text-2">{ct(`confidence.${c}`)}</span>
            {loading ? <Skeleton className="h-4 w-6" /> : <span className="font-mono text-body text-text tnum">{counts[c]}</span>}
          </div>
        ))}
      </div>
    </Panel>
  );
}

function Patterns({ patterns }: { patterns: Pattern[] }) {
  const { ct } = useCrashT();
  return (
    <Panel className="flex min-h-0 flex-1 flex-col gap-3 p-5">
      <SectionLabel>{ct("side.patterns")}</SectionLabel>
      {patterns.length === 0 ? (
        <p className="text-small text-text-3">{ct("side.noPatterns")}</p>
      ) : (
        <ul className="flex min-h-0 flex-col gap-3 overflow-y-auto">
          {patterns.map((p) => (
            <li key={`${p.factor}:${p.value}`}>
              <PatternLine pattern={p} />
            </li>
          ))}
        </ul>
      )}
    </Panel>
  );
}
