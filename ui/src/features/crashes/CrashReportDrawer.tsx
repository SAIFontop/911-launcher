import { useNavigate } from "@tanstack/react-router";
import { Copy, Download, FileWarning, RefreshCw, Wrench } from "lucide-react";
import { useState, type ReactNode } from "react";
import { Button, Drawer, IconButton, SectionLabel, Skeleton, StatusPill, TabPanel, Tabs, Tag, cn, toast } from "@/design";
import { PatternLine } from "./PatternLine";
import { ExportDialog } from "./ExportDialog";
import { useCrashReport, useReanalyze } from "./hooks";
import type { CrashReport, KbMatch } from "./ipc.gen";
import { CONFIDENCE_TONE, crashTitle, fixRoute, flaggedModules, formatDateTime, formatMb, kbText } from "./model";
import { useCrashT } from "./strings";

type Tab = "cause" | "details" | "log";

/** The report for one crash: cause, evidence, fix buttons, confidence (SYSTEM.md 2.5, DESIGN.md §9). */
export function CrashReportDrawer({ id, onClose }: { id: string | null; onClose(): void }) {
  const { ct, tr, lang } = useCrashT();
  const report = useCrashReport(id);
  const reanalyze = useReanalyze();
  const [tab, setTab] = useState<Tab>("cause");
  const [exporting, setExporting] = useState(false);
  const r = report.data;
  const title = r ? crashTitle(
        {
          summary: r.summary,
          title_en: r.primary?.en.title ?? null,
          title_ar: r.primary?.ar.title ?? null,
          exception_code: r.dump?.exception_code,
          module: r.dump?.module,
        },
        lang,
        tr,
      ) : "";

  return (
    <>
      <Drawer
        open={id != null}
        onOpenChange={(o) => {
          if (!o) {
            onClose();
            setTab("cause");
          }
        }}
        width={640}
        closeLabel={ct("report.close")}
        title={r ? title : "…"}
        description={r ? [formatDateTime(r.at, lang), r.context.server_name].filter(Boolean).join(" · ") : undefined}
        footer={
          r && (
            <>
              <Button variant="secondary" icon={<Download />} onClick={() => setExporting(true)}>
                {ct("report.export")}
              </Button>
              <Button
                variant="ghost"
                icon={<RefreshCw className={cn(reanalyze.isPending && "animate-spin")} />}
                disabled={reanalyze.isPending || !r.dump_exists}
                onClick={() =>
                  reanalyze.mutate(r.id, { onSuccess: () => toast({ tone: "ok", title: ct("report.reanalyzed") }) })
                }
              >
                {ct("report.reanalyze")}
              </Button>
              {!r.dump_exists && (
                <span className="ms-auto flex items-center gap-2 text-small text-text-3">
                  <FileWarning className="size-4" />
                  {ct("report.dumpGone")}
                </span>
              )}
            </>
          )
        }
      >
        {!r ? (
          <div className="flex flex-col gap-3 pt-2">
            <Skeleton className="h-7 w-40" />
            <Skeleton className="h-24 w-full" />
            <Skeleton className="h-10 w-2/3" />
          </div>
        ) : (
          <div className="flex flex-col gap-4" data-testid="crash-report" data-confidence={r.confidence}>
            <div className="flex flex-wrap items-center gap-2">
              <StatusPill tone={CONFIDENCE_TONE[r.confidence]}>{ct(`confidence.${r.confidence}`)}</StatusPill>
              <Tag mono className="h-6" dir="ltr">
                {r.short_signature}
              </Tag>
              <IconButton
                label={ct("report.copy")}
                className="size-7"
                onClick={() => {
                  void navigator.clipboard?.writeText(r.signature);
                  toast({ tone: "ok", title: ct("report.copied") });
                }}
              >
                <Copy className="size-3.5" />
              </IconButton>
            </div>
            <Tabs
              value={tab}
              onValueChange={(v) => setTab(v as Tab)}
              items={(["cause", "details", "log"] as const).map((v) => ({ value: v, label: ct(`report.tabs.${v}`) }))}
            >
              <TabPanel value="cause" className="pt-5 outline-none">
                <CauseTab report={r} />
              </TabPanel>
              <TabPanel value="details" className="pt-5 outline-none">
                <DetailsTab report={r} />
              </TabPanel>
              <TabPanel value="log" className="pt-5 outline-none">
                <LogTab report={r} />
              </TabPanel>
            </Tabs>
          </div>
        )}
      </Drawer>
      {r && <ExportDialog open={exporting} onOpenChange={setExporting} report={r} />}
    </>
  );
}

/* ---------------- Cause ---------------- */

function CauseTab({ report: r }: { report: CrashReport }) {
  const { ct, lang } = useCrashT();
  const navigate = useNavigate();
  const primary = r.primary;
  const ctx = r.context;
  return (
    <div className="flex flex-col gap-6">
      {primary ? (
        <Section label={ct("report.cause")}>
          <p className="text-body leading-relaxed text-text">{kbText(primary, lang).cause}</p>
        </Section>
      ) : (
        <Section label={ct("report.cause")}>
          <div className="flex flex-col gap-1.5">
            <span className="text-body font-medium text-text">{ct("report.unknownTitle")}</span>
            <span className="text-body text-text-2">{ct("report.unknownLine")}</span>
            <span className="font-mono text-small text-text-3 rtl:text-right" dir="ltr">
              {r.summary}
            </span>
          </div>
        </Section>
      )}

      {primary && primary.evidence.length > 0 && (
        <Section label={ct("report.evidence")}>
          <EvidenceList match={primary} />
        </Section>
      )}

      {primary && (
        <Section label={ct("report.fixes")}>
          {primary.fix_ids.length === 0 ? (
            <p className="text-small text-text-3">{ct("report.noFix")}</p>
          ) : (
            <div className="flex flex-wrap gap-2">
              {primary.fix_ids.map((fix, i) => (
                <Button
                  key={fix}
                  size="sm"
                  variant={i === 0 ? "primary" : "secondary"}
                  icon={<Wrench />}
                  data-fix-id={fix}
                  onClick={() => void navigate({ to: fixRoute(fix), search: { fix } as never })}
                >
                  {ct(`fix.${fix}`, { defaultValue: fix })}
                </Button>
              ))}
            </div>
          )}
        </Section>
      )}

      {r.patterns.length > 0 && (
        <Section label={ct("report.patternNote")}>
          <div className="flex flex-col gap-3">
            {r.patterns.map((p) => (
              <PatternLine key={`${p.factor}:${p.value}`} pattern={p} />
            ))}
          </div>
        </Section>
      )}

      {r.also.length > 0 && (
        <Section label={ct("report.also")}>
          <ul className="flex flex-col gap-2">
            {r.also.map((m) => (
              <li key={m.kb_id} className="flex items-center gap-3">
                <StatusPill tone={CONFIDENCE_TONE[m.confidence]} className="shrink-0">
                  {ct(`confidence.${m.confidence}`)}
                </StatusPill>
                <span className="truncate text-body text-text-2">{kbText(m, lang).title}</span>
              </li>
            ))}
          </ul>
        </Section>
      )}

      <Section label={ct("report.context")}>
        {ctx.source === "history" && <p className="mb-3 text-small text-text-3">{ct("report.contextHistory")}</p>}
        <KV>
          <Row label={ct("report.server")}>{ctx.server_name ?? ctx.server_key ?? ct("report.none")}</Row>
          <Row label={ct("report.profile")}>{ctx.profile_id ?? ct("report.none")}</Row>
          <Row label={ct("report.mods")}>
            {ctx.mods.length ? (
              <span className="flex flex-wrap gap-1.5">
                {ctx.mods.map((m) => (
                  <Tag key={m} mono className="h-6">
                    {m}
                  </Tag>
                ))}
              </span>
            ) : (
              ct("report.none")
            )}
          </Row>
          {ctx.minutes_since_mod_change != null && (
            <Row label={ct("report.modChange")}>{ct("report.modChangeValue", { minutes: Math.round(ctx.minutes_since_mod_change) })}</Row>
          )}
          <Row label={ct("report.vram")} mono>
            {ctx.vram_mb != null ? ct("report.mb", { value: formatMb(ctx.vram_mb) }) : ct("report.none")}
          </Row>
        </KV>
      </Section>
    </div>
  );
}

function EvidenceList({ match }: { match: KbMatch }) {
  const { ct } = useCrashT();
  return (
    <ul className="flex flex-col gap-2">
      {match.evidence.map((e, i) => (
        <li key={i} className="glass flex items-center gap-3 rounded-md px-3 py-2">
          <span className="w-28 shrink-0 text-small text-text-3">{ct(`evidence.${e.kind}`, { defaultValue: e.kind })}</span>
          <span className="min-w-0 flex-1 truncate font-mono text-small text-text rtl:text-right" dir="ltr">
            {e.detail}
          </span>
        </li>
      ))}
    </ul>
  );
}

/* ---------------- Details ---------------- */

function DetailsTab({ report: r }: { report: CrashReport }) {
  const { ct } = useCrashT();
  const d = r.dump;
  const m = r.memory;
  const f = r.fivem;
  const flagged = flaggedModules(r);
  const uptime = d?.process_uptime_s;
  return (
    <div className="flex flex-col gap-6">
      <Section label={ct("report.crash")}>
        {!d ? (
          <div className="flex flex-col gap-1">
            <span className="text-body text-warn">{ct("report.dumpError")}</span>
            {r.dump_error && (
              <span className="font-mono text-small text-text-3" dir="ltr">
                {r.dump_error}
              </span>
            )}
          </div>
        ) : (
          <KV>
            <Row label={ct("report.exception")} mono>
              {d.exception_name} ({d.exception_code})
            </Row>
            {d.access && d.access_address && (
              <Row label={ct("report.access")} mono>
                {ct("report.accessValue", { kind: ct(`report.accessKind.${d.access}`, { defaultValue: d.access }), address: d.access_address })}
              </Row>
            )}
            <Row label={ct("report.faulting")}>
              <span className="flex items-center gap-2">
                <span className="font-mono" dir="ltr">
                  {d.module ?? d.exception_address}
                  {d.offset ? `+${d.offset}` : ""}
                </span>
                {d.module_category && (
                  <Tag className="h-6" tone={d.module_category === "overlay" || d.module_category === "injector" ? "warn" : "neutral"}>
                    {ct(`category.${d.module_category}`)}
                  </Tag>
                )}
              </span>
            </Row>
            {uptime != null && (
              <Row label={ct("report.uptime")} mono>
                {ct("report.uptimeValue", { minutes: Math.floor(uptime / 60), seconds: Math.round(uptime % 60) })}
              </Row>
            )}
            <Row label={ct("report.build")} mono>
              {f.build ?? ct("report.none")}
            </Row>
            {f.game_state && <Row label={ct("report.gameState")}>{f.game_state}</Row>}
            <Row label={ct("report.signature")} mono>
              <span className="break-all">{r.signature}</span>
            </Row>
          </KV>
        )}
      </Section>

      <Section label={ct("report.fivem")}>
        <KV>
          <Row label={ct("report.fivemSignature")} mono>
            {f.signature ?? ct("report.none")}
          </Row>
          <Row label={ct("report.fivemName")} mono>
            {f.name ?? ct("report.none")}
          </Row>
          {f.known_explanation && <Row label={ct("report.fivemKnown")}>{f.known_explanation}</Row>}
          {f.gpu && <Row label={ct("report.gpu")}>{f.gpu}</Row>}
          {f.packs_used != null && f.packs_max != null && (
            <Row label={ct("report.packs")} mono>
              {ct("report.of", { used: f.packs_used, total: f.packs_max })}
            </Row>
          )}
        </KV>
      </Section>

      <Section label={ct("report.memory")}>
        <KV>
          {m.memory_load_pct != null && (
            <Row label={ct("report.ramLoad")} mono tone={m.memory_load_pct >= 90 ? "warn" : undefined}>
              {ct("report.pct", { value: m.memory_load_pct })}
            </Row>
          )}
          {m.commit_used_mb != null && m.commit_limit_mb != null && (
            <Row label={ct("report.commit")} mono>
              {ct("report.of", { used: formatMb(m.commit_used_mb), total: ct("report.mb", { value: formatMb(m.commit_limit_mb) }) })}
            </Row>
          )}
          {m.pagefile_free_mb != null && (
            <Row label={ct("report.pagefile")} mono>
              {ct("report.mb", { value: formatMb(m.pagefile_free_mb) })}
            </Row>
          )}
          {m.process_private_mb != null && (
            <Row label={ct("report.processPrivate")} mono>
              {ct("report.mb", { value: formatMb(m.process_private_mb) })}
            </Row>
          )}
          {m.streaming_oom != null && (
            <Row label={ct("report.streamingOom")} tone={m.streaming_oom ? "warn" : undefined}>
              {m.streaming_oom ? ct("report.yes") : ct("report.no")}
            </Row>
          )}
        </KV>
      </Section>

      <Section label={ct("report.flagged")} trailing={d && <span className="text-small text-text-3">{ct("report.modulesCount", { count: d.modules.length })}</span>}>
        {flagged.length === 0 ? (
          <p className="text-small text-text-3">{ct("report.noFlagged")}</p>
        ) : (
          <ul className="flex flex-col gap-2">
            {flagged.map((mod) => (
              <li key={`${mod.name}${mod.base}`} className="glass flex items-center gap-3 rounded-md px-3 py-2">
                <span className="min-w-0 flex-1 truncate font-mono text-small text-text rtl:text-right" dir="ltr">
                  {mod.name}
                </span>
                <Tag className="h-6" tone={mod.category === "injector" ? "danger" : "warn"}>
                  {ct(`category.${mod.category}`)}
                </Tag>
              </li>
            ))}
          </ul>
        )}
      </Section>

      <Section label={ct("report.stack")}>
        {!d || d.stack.length === 0 ? (
          <p className="text-small text-text-3">{ct("report.noStack")}</p>
        ) : (
          <div className="flex flex-col gap-2">
            <ol className="glass flex flex-col rounded-md py-1.5 font-mono text-small" dir="ltr">
              {d.stack.slice(0, 16).map((fr, i) => (
                <li key={i} className="flex gap-3 px-3 py-0.5">
                  <span className="w-5 shrink-0 text-end text-text-3 tnum">{i}</span>
                  <span className={cn("min-w-0 flex-1 truncate", fr.trust === "scan" ? "text-text-2" : "text-text")}>
                    {fr.module ?? "?"}+{fr.offset}
                  </span>
                  <span className="text-text-3">{fr.trust}</span>
                </li>
              ))}
            </ol>
            <span className="text-small text-text-3">{ct("report.stackHint")}</span>
          </div>
        )}
      </Section>
    </div>
  );
}

/* ---------------- Log ---------------- */

function LogTab({ report: r }: { report: CrashReport }) {
  const { ct, lang } = useCrashT();
  return (
    <div className="flex flex-col gap-6">
      <Section label={ct("report.events")}>
        {r.events.length === 0 ? (
          <p className="text-small text-text-3">{ct("report.noEvents")}</p>
        ) : (
          <ul className="flex flex-col gap-2">
            {r.events.map((e, i) => (
              <li key={i} className="glass flex flex-col gap-1 rounded-md px-3 py-2">
                <span className="flex items-center gap-2 font-mono text-small text-text-2" dir="ltr">
                  <span className="text-text">{e.log}</span>
                  <span>{e.id}</span>
                  <span>{e.provider}</span>
                  <span className="ms-auto text-text-3">{formatDateTime(e.at, lang)}</span>
                </span>
                <span className="text-small text-text-2">{e.summary}</span>
              </li>
            ))}
          </ul>
        )}
      </Section>
      <Section
        label={ct("report.logTail")}
        trailing={
          r.log_file && (
            <span className="truncate font-mono text-small text-text-3" dir="ltr">
              {r.log_file}
            </span>
          )
        }
      >
        {r.log_tail.length === 0 ? (
          <p className="text-small text-text-3">{ct("report.noLog")}</p>
        ) : (
          <pre
            className="glass max-h-80 overflow-auto rounded-md px-3 py-2 font-mono text-micro leading-relaxed whitespace-pre text-text-2"
            dir="ltr"
          >
            {r.log_tail.join("\n")}
          </pre>
        )}
      </Section>
    </div>
  );
}

/* ---------------- Bits ---------------- */

function Section({ label, children, trailing }: { label: ReactNode; children: ReactNode; trailing?: ReactNode }) {
  return (
    <section className="flex flex-col gap-3">
      <SectionLabel rule trailing={trailing}>
        {label}
      </SectionLabel>
      {children}
    </section>
  );
}

function KV({ children }: { children: ReactNode }) {
  return <dl className="grid grid-cols-[minmax(0,180px)_minmax(0,1fr)] gap-x-4 gap-y-2">{children}</dl>;
}

function Row({ label, children, mono, tone }: { label: ReactNode; children: ReactNode; mono?: boolean; tone?: "warn" }) {
  return (
    <>
      <dt className="text-small text-text-3">{label}</dt>
      <dd className={cn("min-w-0 text-small text-text", mono && "font-mono tnum rtl:text-right", tone === "warn" && "text-warn")} >
        {children}
      </dd>
    </>
  );
}
