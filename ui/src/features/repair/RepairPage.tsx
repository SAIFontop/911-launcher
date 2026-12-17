import { useNavigate, useSearch } from "@tanstack/react-router";
import { ShieldCheck, TriangleAlert, Wrench } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { Button, EmptyState, PageHeader, Panel, SectionLabel, Skeleton, StatusPill, Tabs, Tag, cn, toast } from "@/design";
import { useSelectedServer } from "@/app/useSelectedServer";
import { CachePanel } from "./CachePanel";
import { FixDrawer, errorText } from "./FixDrawer";
import { ResultsList } from "./ResultsList";
import { ScanRing } from "./ScanRing";
import { useModsHealth, useProgress, useRepairStatus, useScan, useScanUpdates, useUndo } from "./hooks";
import type { CheckResult, LastCrash, ScanKind } from "./ipc.gen";
import { FIX_ROUTES, SEVERITY_TONE, fixAllCandidates, formatWhen, latestReport, mergeModsHealth } from "./model";
import { useRepairT } from "./strings";

const WEEK = 7 * 24 * 3_600_000;

/**
 * DESIGN.md §9 Repair: one big Scan button with a progress ring, results ordered by severity with
 * a one-click fix each, "what will change" before every fix, then progress and the result.
 * `#/repair?fix=<id>` (from the crash report) opens that fix directly.
 */
export function RepairPage() {
  const { rt, t, lang } = useRepairT();
  useScanUpdates();
  const navigate = useNavigate();
  const search = useSearch({ strict: false }) as { fix?: string };
  const status = useRepairStatus();
  const mods = useModsHealth();
  const scan = useScan();
  const undo = useUndo();
  const { entry } = useSelectedServer();
  const [kind, setKind] = useState<ScanKind>("quick");
  const [drawer, setDrawer] = useState<{ fixId: string; from: CheckResult | null } | null>(null);
  const [showPassed, setShowPassed] = useState(false);

  const scanning = scan.isPending || !!status.data?.scanning;
  const progress = useProgress(["scan"], scanning);
  const raw = latestReport(status.data?.last_quick, status.data?.last_full);
  const report = raw ? mergeModsHealth(raw, mods.data ?? null) : null;
  const problems = report ? report.results.filter((r) => r.severity !== "ok") : [];
  const fixAll = fixAllCandidates(report);

  const runScan = useCallback(
    (k: ScanKind) => {
      if (scan.isPending) return;
      scan.mutate(k, { onError: (e) => toast({ tone: "danger", title: rt("error.generic"), description: errorText(e) }) });
    },
    [scan, rt],
  );

  const openFix = useCallback(
    (fixId: string, from: CheckResult | null = null) => {
      const route = FIX_ROUTES[fixId];
      if (route) void navigate({ to: route, search: { fix: fixId } as never });
      else setDrawer({ fixId, from });
    },
    [navigate],
  );

  // `?fix=<id>`: open the fix (or hand it to the section that owns it) once, then clear the URL.
  useEffect(() => {
    const fix = search.fix;
    if (!fix) return;
    const route = FIX_ROUTES[fix];
    if (route) {
      void navigate({ to: route, search: { fix } as never, replace: true });
      return;
    }
    setDrawer({ fixId: fix, from: null });
    void navigate({ to: "/repair", search: {} as never, replace: true });
  }, [search.fix, navigate]);

  const undoReset = async (id: string) => {
    try {
      await undo.mutateAsync(id);
      toast({ tone: "ok", title: rt("outcome.undone") });
      runScan("quick");
    } catch (e) {
      toast({ tone: "danger", title: rt("outcome.undoFailed"), description: errorText(e) });
    }
  };

  const kindTabs = (
    <Tabs
      value={kind}
      onValueChange={(v) => setKind(v as ScanKind)}
      items={[
        { value: "quick", label: rt("scan.quick") },
        { value: "full", label: rt("scan.full") },
      ]}
    />
  );

  return (
    <div className="flex h-full flex-col">
      <PageHeader
        icon={<Wrench />}
        title={t("nav.repair")}
        description={t("pages.repair.description")}
        art={entry ? { seed: entry.server.key, color: entry.color, bannerUrl: entry.server.banner_url } : null}
        tools={
          <>
            {status.data?.game_running && (
              <StatusPill tone="warn" pulse>
                {rt("results.running")}
              </StatusPill>
            )}
            {status.data && !status.data.fivem_found && <StatusPill tone="danger">{rt("results.noFivem")}</StatusPill>}
          </>
        }
      />
      <div className="flex min-h-0 flex-1 gap-5 px-10 pt-6 pb-8">
        <Panel className="flex min-h-0 min-w-0 flex-1 flex-col" data-testid="repair-main">
          {status.isLoading ? (
            <div className="flex flex-col gap-3 p-6">
              <Skeleton className="h-6 w-40" />
              <Skeleton className="h-14 w-full" />
              <Skeleton className="h-14 w-full" />
              <Skeleton className="h-14 w-full" />
            </div>
          ) : !report ? (
            <div className="flex flex-1 flex-col items-center justify-center gap-6 px-8" data-testid="repair-hero">
              <ScanRing scanning={scanning} progress={progress} scanned={false} onScan={() => runScan(kind)} />
              <div className="flex flex-col items-center gap-2">
                {kindTabs}
                <p className="max-w-sm text-center text-small text-text-3">{kind === "full" ? rt("scan.fullHint") : rt("scan.quickHint")}</p>
              </div>
            </div>
          ) : (
            <>
              <div className="flex h-14 shrink-0 items-center gap-2 border-b border-line px-6">
                <SectionLabel className="me-auto">{rt("results.title")}</SectionLabel>
                {(["error", "warning", "info"] as const).map((s) =>
                  report.counts[s] > 0 ? (
                    <Tag key={s} tone={SEVERITY_TONE[s]} mono className="h-6">
                      {rt(`severity.${s}`)} {report.counts[s]}
                    </Tag>
                  ) : null,
                )}
                <Button size="sm" variant="ghost" onClick={() => setShowPassed((v) => !v)}>
                  {showPassed ? rt("results.hidePassed") : rt("results.showPassed")}
                </Button>
                {fixAll.length > 0 && (
                  <Button size="sm" variant="secondary" disabled={scanning} onClick={() => openFix("all")} data-testid="fix-all">
                    {rt("results.fixAll")}
                  </Button>
                )}
              </div>
              {status.data?.last_crash && Date.now() - status.data.last_crash.at < WEEK && (
                <CrashBanner crash={status.data.last_crash} lang={lang} onOpen={() => void navigate({ to: "/crashes" })} />
              )}
              <div className={cn("min-h-0 flex-1 overflow-y-auto transition-opacity duration-(--dur-base)", scanning && "opacity-60")}>
                {problems.length === 0 && !showPassed ? (
                  <EmptyState
                    icon={<ShieldCheck />}
                    title={rt("results.clean")}
                    line={rt("results.cleanLine")}
                    action={
                      <Button variant="secondary" onClick={() => setShowPassed(true)}>
                        {rt("results.showPassed")}
                      </Button>
                    }
                  />
                ) : (
                  <ResultsList results={report.results} showPassed={showPassed} onFix={openFix} busy={scanning} />
                )}
              </div>
            </>
          )}
        </Panel>
        <aside className="flex w-[340px] shrink-0 flex-col gap-4">
          {report && (
            <Panel className="flex flex-col items-center gap-3 px-5 pt-5 pb-4" data-testid="scan-station">
              <ScanRing size={136} scanning={scanning} progress={progress} scanned onScan={() => runScan(kind)} />
              {kindTabs}
              <span className="font-mono text-micro text-text-3 tnum">
                {rt("scan.last", { kind: rt(`scan.${report.kind}`), time: formatWhen(report.finished_at, lang) })}
              </span>
            </Panel>
          )}
          <CachePanel onOpen={(id) => openFix(id)} resetBackupId={status.data?.reset_backup_id} onUndoReset={(id) => void undoReset(id)} busy={scanning || undo.isPending} />
        </aside>
      </div>
      <FixDrawer fixId={drawer?.fixId ?? null} from={drawer?.from} onClose={() => setDrawer(null)} onChanged={() => runScan("quick")} />
    </div>
  );
}

function CrashBanner({ crash, lang, onOpen }: { crash: LastCrash; lang: "en" | "ar"; onOpen(): void }) {
  const { rt } = useRepairT();
  return (
    <div className="flex shrink-0 items-center gap-3 border-b border-line bg-danger/5 px-6 py-2.5 [&>svg]:size-4 [&>svg]:shrink-0" data-testid="crash-banner">
      <TriangleAlert className="text-danger" />
      <span className="text-micro font-semibold tracking-[0.06em] text-danger uppercase">{rt("crash.last")}</span>
      <span className="min-w-0 flex-1 truncate text-small text-text">{crash.summary}</span>
      <span className="font-mono text-micro text-text-3 tnum">{formatWhen(crash.at, lang)}</span>
      <Button size="sm" variant="ghost" onClick={onOpen}>
        {rt("crash.open")}
      </Button>
    </div>
  );
}
