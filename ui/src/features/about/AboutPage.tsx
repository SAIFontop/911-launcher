import { useMutation } from "@tanstack/react-query";
import {
  ArrowUpRight,
  Box,
  Cpu,
  Download,
  FileText,
  Globe,
  Info,
  Library,
  RefreshCw,
  Search,
  ShieldCheck,
  Timer,
  type LucideIcon,
} from "lucide-react";
import { useMemo, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Button, cn, DiscordIcon, Drawer, Emblem, Input, PageHeader, Panel, SectionLabel, Skeleton, StatusPill, Tabs, Tag, toast, Tooltip, type Tone } from "@/design";
import { useSelectedServer } from "@/app/useSelectedServer";
import { checkForUpdate, component, useAppInfo, useLicenses } from "@/lib/build";
import { asIpcError, hasBackend } from "@/lib/ipc/backend";
import { DISCORD_INVITE, openDiscord } from "@/lib/community";
import { commands, type AboutLink, type ComponentInfo, type ComponentState, type Ecosystem, type UpdateState, type UpdateStatus } from "@/lib/ipc/core.gen";
import { countBy, ECOSYSTEMS, filterPackages, groupLicenses, normalizeLicense } from "./licenses";

const STATE_TONE: Record<ComponentState, Tone> = {
  present: "ok",
  user_supplied: "blue",
  excluded: "neutral",
  missing: "danger",
  hash_mismatch: "danger",
};

const UPDATE_TONE: Record<UpdateState | "idle", Tone> = {
  idle: "neutral",
  up_to_date: "ok",
  available: "accent",
  unreachable: "warn",
  error: "danger",
  disabled: "neutral",
};

const COMPONENT_ICON: Record<ComponentInfo["id"], LucideIcon> = { helper: ShieldCheck, presentmon: Timer, gtaformats: Box };

function useErrorText() {
  const { t, i18n } = useTranslation();
  return (e: unknown) => {
    const err = asIpcError(e);
    return i18n.exists(err.message_key) ? t(err.message_key) : (err.detail ?? err.code);
  };
}

function openLink(link: AboutLink, onError: (e: unknown) => void) {
  if (!hasBackend()) return;
  commands.appOpenLink(link).catch(onError);
}

/** DESIGN.md §9: cinematic header, then the launcher's identity — not a table of facts. */
export function AboutPage() {
  const { t } = useTranslation();
  const { entry } = useSelectedServer();
  const [licensesOpen, setLicensesOpen] = useState(false);
  return (
    <div className="flex h-full flex-col">
      <PageHeader
        icon={<Info />}
        title={t("nav.about")}
        description={t("about.description")}
        art={entry ? { seed: entry.server.key, color: entry.color, bannerUrl: entry.server.banner_url } : null}
      />
      <div className="min-h-0 flex-1 overflow-y-auto" data-testid="about-page">
        <div className="mx-auto flex max-w-[1180px] flex-col gap-10 px-10 pt-8 pb-12">
          <Identity />
          <Components />
          <Credits />
          <OpenSource onOpenAll={() => setLicensesOpen(true)} />
        </div>
      </div>
      <LicensesDrawer open={licensesOpen} onOpenChange={setLicensesOpen} />
    </div>
  );
}

/* ---------------------------------------------------------------- identity + updates */

function Identity() {
  const { t } = useTranslation();
  const { data } = useAppInfo();
  const b = data?.build;
  return (
    <section className="relative isolate grid grid-cols-[1fr_380px] items-stretch gap-6">
      <div className="relative flex min-w-0 flex-col justify-center gap-5 py-2">
        {/* the light bar: one red and one blue lamp, glowing behind the name */}
        <div aria-hidden className="pointer-events-none absolute -start-10 top-1/2 -z-10 h-48 w-[560px] -translate-y-1/2">
          <div className="absolute start-0 top-6 h-24 w-64 rounded-full bg-siren-red/25 blur-3xl" />
          <div className="absolute start-56 top-10 h-24 w-64 rounded-full bg-siren-blue/20 blur-3xl" />
        </div>
        <div className="flex items-center gap-3">
          <span aria-hidden className="h-2 w-12 rounded-full bg-siren-red shadow-[0_0_18px_var(--color-siren-red-glow)]" />
          <span aria-hidden className="h-2 w-12 rounded-full bg-siren-blue shadow-[0_0_18px_var(--color-siren-blue-glow)]" />
          <span className="text-micro font-semibold tracking-[0.06em] text-text-2 uppercase">{t("about.tagline")}</span>
        </div>
        <div className="flex items-center gap-5">
          <Emblem className="size-20 shadow-[0_0_40px_rgba(31,220,176,0.35)]" />
          <h2 className="font-display text-display font-bold tracking-[0.02em] text-text uppercase" data-testid="about-name">
            <bdi dir="ltr">{t("about.name")}</bdi>
          </h2>
        </div>
        <div className="flex flex-wrap items-center gap-2" data-testid="about-build">
          {b ? (
            <>
              <span className="me-2 font-mono text-h2 font-medium tnum text-text">{`v${b.version}`}</span>
              <Tooltip content={t("about.build.commit")}>
                <Tag mono>{b.commit}</Tag>
              </Tooltip>
              <Tooltip content={t("about.build.date")}>
                <Tag mono>{b.build_date}</Tag>
              </Tooltip>
              <Tag tone={b.variant === "full" ? "neutral" : "blue"}>{t(`about.build.variant.${b.variant}`)}</Tag>
              {b.profile !== "release" && <Tag tone="warn">{t("about.build.debug")}</Tag>}
              <Tooltip content={t("about.build.runtime")}>
                <Tag mono>{`${b.target} · tauri ${b.tauri}`}</Tag>
              </Tooltip>
            </>
          ) : (
            <Skeleton className="h-7 w-96" />
          )}
        </div>
        <div className="flex items-center gap-3">
          <Button
            variant="secondary"
            icon={<DiscordIcon />}
            className="border-[#5865F2]/50 hover:border-[#5865F2] hover:bg-[#5865F2]/15"
            onClick={() => openDiscord((e) => toast({ tone: "danger", title: t("about.linkFailed"), description: asIpcError(e).detail ?? asIpcError(e).code }))}
            data-testid="about-discord"
          >
            {t("about.community.join")}
          </Button>
          <span className="font-mono text-small text-text-3" dir="ltr">
            {DISCORD_INVITE}
          </span>
        </div>
      </div>
      <UpdatePanel />
    </section>
  );
}

export function UpdatePanel() {
  const { t, i18n } = useTranslation();
  const errText = useErrorText();
  const [status, setStatus] = useState<UpdateStatus | null>(null);
  const check = useMutation({ mutationFn: checkForUpdate, onSuccess: setStatus });
  const install = useMutation({
    mutationFn: () => commands.appUpdateInstall(),
    onError: (e) => toast({ tone: "danger", title: t("about.update.installFailed"), description: errText(e) }),
  });
  const state: UpdateState | "idle" = status?.state ?? "idle";
  const time = status ? new Date(status.checked_at).toLocaleTimeString(i18n.language, { hour: "2-digit", minute: "2-digit" }) : null;

  return (
    <Panel className="flex flex-col gap-4 p-6" data-testid="about-update">
      <div className="flex items-center justify-between gap-3">
        <SectionLabel>{t("about.update.title")}</SectionLabel>
        <StatusPill tone={UPDATE_TONE[state]} pulse={check.isPending}>
          <span data-testid="about-update-state">{check.isPending ? t("about.update.checking") : t(`about.update.state.${state}`, { version: status?.version ?? "" })}</span>
        </StatusPill>
      </div>
      <p className="min-h-10 text-small text-text-2">
        {check.isPending ? t("about.update.line.checking") : t(`about.update.line.${state}`, { version: status?.version ?? "" })}
      </p>
      {status?.detail && state !== "up_to_date" && (
        <p className="truncate font-mono text-micro text-text-3" title={status.detail}>
          {status.detail}
        </p>
      )}
      <div className="mt-auto flex items-center gap-3">
        {state === "available" ? (
          <Button variant="secondary" icon={<Download />} disabled={install.isPending} onClick={() => install.mutate()}>
            {install.isPending ? t("about.update.installing") : t("about.update.install", { version: status?.version ?? "" })}
          </Button>
        ) : (
          <Button variant="secondary" icon={<RefreshCw className={cn(check.isPending && "animate-spin")} />} disabled={check.isPending} onClick={() => check.mutate()} data-testid="about-update-check">
            {t("about.update.check")}
          </Button>
        )}
        {time && <span className="text-small text-text-3">{t("about.update.checkedAt", { time })}</span>}
      </div>
    </Panel>
  );
}

/* ---------------------------------------------------------------- components */

function Components() {
  const { t } = useTranslation();
  const { data } = useAppInfo();
  return (
    <section className="flex flex-col gap-4">
      <SectionLabel rule>{t("about.components.title")}</SectionLabel>
      <div className="grid grid-cols-3 gap-4" data-testid="about-components">
        {(["helper", "presentmon", "gtaformats"] as const).map((id) => (
          <ComponentTile key={id} id={id} info={component(data, id)} />
        ))}
      </div>
    </section>
  );
}

function ComponentTile({ id, info }: { id: ComponentInfo["id"]; info: ComponentInfo | undefined }) {
  const { t } = useTranslation();
  const errText = useErrorText();
  const Icon = COMPONENT_ICON[id];
  const ping = useMutation({
    mutationFn: () => commands.appGtaformatsPing(),
    onSuccess: (p) => toast({ tone: "ok", title: t("about.components.testOk"), description: t("about.components.testDetail", { protocol: p.protocol, version: p.version }) }),
    onError: (e) => toast({ tone: "danger", title: t("about.components.testFailed"), description: errText(e) }),
  });
  const canPing = id === "gtaformats" && hasBackend() && (info?.state === "present" || info?.state === "user_supplied");
  return (
    <Panel className="relative flex min-w-0 flex-col gap-3 overflow-hidden p-5" data-testid={`about-component-${id}`}>
      <div className="flex items-center gap-3">
        <span className="glass inline-flex size-10 shrink-0 items-center justify-center rounded-md text-text [&_svg]:size-5 [&_svg]:stroke-[1.75]">
          <Icon />
        </span>
        <div className="flex min-w-0 flex-col">
          <span className="truncate text-body font-semibold text-text">{t(`about.components.${id}.name`)}</span>
          <span className="truncate text-small text-text-2">{t(`about.components.${id}.line`)}</span>
        </div>
      </div>
      <div className="flex items-center justify-between gap-2">
        {info ? (
          <StatusPill tone={STATE_TONE[info.state]}>
            <span data-testid={`about-component-${id}-state`}>{t(`about.components.state.${info.state}`)}</span>
          </StatusPill>
        ) : (
          <Skeleton className="h-6 w-24" rounded="full" />
        )}
        {canPing && (
          <Button variant="ghost" size="sm" disabled={ping.isPending} onClick={() => ping.mutate()} data-testid="about-gtaformats-test">
            {t("about.components.test")}
          </Button>
        )}
      </div>
      <p className="truncate font-mono text-micro text-text-3" title={info?.path ?? undefined}>
        {info?.path ?? t(`about.components.noPath.${info?.state === "excluded" ? "excluded" : "missing"}`)}
      </p>
    </Panel>
  );
}

/* ---------------------------------------------------------------- credits */

function Credits() {
  const { t } = useTranslation();
  const errText = useErrorText();
  const { data } = useAppInfo();
  const distributable = data?.build.variant === "distributable";
  const onError = (e: unknown) => toast({ tone: "danger", title: t("about.linkFailed"), description: errText(e) });
  return (
    <section className="flex flex-col gap-4">
      <SectionLabel rule>{t("about.credits.title")}</SectionLabel>
      <div className="grid grid-cols-3 gap-4">
        <CreditCard
          icon={Globe}
          name={t("about.credits.dbip.name")}
          by={t("about.credits.dbip.by")}
          license={t("about.credits.dbip.license")}
          line={t("about.credits.dbip.line")}
          testId="about-credit-dbip"
          lead={
            // CC BY 4.0 attribution, wording required by DB-IP (crates/l911-servers/data/ATTRIBUTION.md).
            <button type="button" onClick={() => openLink("db_ip", onError)} className="group inline-flex cursor-pointer items-center gap-1 text-start text-body font-semibold text-siren-blue hover:underline" lang="en" dir="ltr">
              {t("about.credits.dbip.attribution")}
              <ArrowUpRight className="size-4 opacity-70 group-hover:opacity-100" />
            </button>
          }
          links={[
            { label: t("about.credits.site"), link: "db_ip" },
            { label: t("about.credits.licenseLink"), link: "cc_by4" },
          ]}
          onError={onError}
        />
        <CreditCard
          icon={Timer}
          name={t("about.credits.presentmon.name")}
          by={t("about.credits.presentmon.by")}
          license={t("about.credits.presentmon.license")}
          line={t("about.credits.presentmon.line")}
          testId="about-credit-presentmon"
          links={[
            { label: t("about.credits.source"), link: "present_mon" },
            { label: t("about.credits.licenseLink"), link: "present_mon_license" },
          ]}
          onError={onError}
        />
        <CreditCard
          icon={Cpu}
          name={t("about.credits.codewalker.name")}
          by={t("about.credits.codewalker.by")}
          license={t("about.credits.codewalker.license")}
          line={distributable ? t("about.credits.codewalker.notIncluded") : t("about.credits.codewalker.line")}
          note={t("about.credits.codewalker.terms")}
          testId="about-credit-codewalker"
          links={[{ label: t("about.credits.source"), link: "code_walker" }]}
          onError={onError}
          dim={distributable}
        />
      </div>
    </section>
  );
}

function CreditCard({
  icon: Icon,
  name,
  by,
  license,
  line,
  lead,
  note,
  links,
  onError,
  dim,
  testId,
}: {
  icon: LucideIcon;
  name: string;
  by: string;
  license: string;
  line: string;
  lead?: ReactNode;
  note?: string;
  links: Array<{ label: string; link: AboutLink }>;
  onError(e: unknown): void;
  dim?: boolean;
  testId: string;
}) {
  return (
    <Panel className={cn("flex min-w-0 flex-col gap-3 p-5", dim && "opacity-70")} data-testid={testId}>
      <div className="flex items-start justify-between gap-3">
        <span className="inline-flex text-text-2 [&_svg]:size-5 [&_svg]:stroke-[1.75]">
          <Icon />
        </span>
        <Tag className="h-6">{license}</Tag>
      </div>
      <div className="flex flex-col gap-0.5">
        <span className="font-display text-h2 font-semibold tracking-[0.02em] text-text uppercase">{name}</span>
        <span className="text-small text-text-3">{by}</span>
      </div>
      {lead}
      <p className="text-small text-text-2">{line}</p>
      {note && <p className="text-micro text-text-3">{note}</p>}
      <div className="mt-auto flex flex-wrap gap-1 pt-1">
        {links.map((l) => (
          <Button key={l.link} variant="ghost" size="sm" icon={<ArrowUpRight />} className="-ms-2" onClick={() => openLink(l.link, onError)}>
            {l.label}
          </Button>
        ))}
      </div>
    </Panel>
  );
}

/* ---------------------------------------------------------------- open source */

function OpenSource({ onOpenAll }: { onOpenAll(): void }) {
  const { t, i18n } = useTranslation();
  const errText = useErrorText();
  const { data, isLoading, error } = useLicenses();
  const fmt = (n: number) => n.toLocaleString(i18n.language);
  const counts = useMemo(() => (data ? countBy(data.packages) : null), [data]);
  const grouped = useMemo(() => (data ? groupLicenses(data.packages, 6) : null), [data]);
  const max = grouped?.groups[0]?.count ?? 1;
  const onError = (e: unknown) => toast({ tone: "danger", title: t("about.linkFailed"), description: errText(e) });

  return (
    <section className="flex flex-col gap-4" data-testid="about-oss">
      <SectionLabel
        rule
        trailing={data && <span className="text-small text-text-3">{t("about.oss.generated", { date: data.generated })}</span>}
      >
        {t("about.oss.title")}
      </SectionLabel>
      {error ? (
        <Panel className="p-6 text-small text-text-2">{errText(error)}</Panel>
      ) : isLoading || !data || !counts || !grouped ? (
        <Skeleton className="h-56" rounded="lg" />
      ) : (
        <Panel className="grid grid-cols-[320px_1fr] gap-10 p-7">
          <div className="flex flex-col gap-6">
            <div className="flex flex-col gap-1">
              <span className="font-mono text-[64px] leading-none font-medium tnum text-text [text-shadow:0_0_32px_var(--color-accent-glow)]" data-testid="about-oss-total">
                {fmt(data.packages.length)}
              </span>
              <span className="text-small text-text-2">{t("about.oss.line")}</span>
            </div>
            <div className="flex gap-6">
              {ECOSYSTEMS.filter((e) => counts[e] > 0).map((e) => (
                <div key={e} className="flex flex-col gap-1">
                  <span className="font-mono text-h2 font-medium tnum text-text">{fmt(counts[e])}</span>
                  <span dir="auto" className="text-micro font-semibold tracking-[0.06em] text-text-3 uppercase">{t(`about.oss.eco.${e}`)}</span>
                </div>
              ))}
            </div>
            <div className="mt-auto flex flex-wrap gap-2">
              <Button variant="secondary" icon={<Library />} onClick={onOpenAll} data-testid="about-oss-all">
                {t("about.oss.all")}
              </Button>
              <Button variant="ghost" icon={<FileText />} onClick={() => openLink("notices", onError)}>
                {t("about.oss.notices")}
              </Button>
            </div>
          </div>
          <ul className="flex flex-col justify-center gap-3" aria-label={t("about.oss.byLicense")}>
            {grouped.groups.map((g) => (
              <LicenseBar key={g.license} label={g.license} count={g.count} max={max} fmt={fmt} />
            ))}
            {grouped.other > 0 && <LicenseBar label={t("about.oss.others")} count={grouped.other} max={max} fmt={fmt} muted />}
          </ul>
        </Panel>
      )}
    </section>
  );
}

function LicenseBar({ label, count, max, fmt, muted }: { label: string; count: number; max: number; fmt(n: number): string; muted?: boolean }) {
  return (
    <li className="grid grid-cols-[220px_1fr_48px] items-center gap-4">
      <span className={cn("truncate font-mono text-small", muted ? "text-text-3" : "text-text")} title={label}>
        <bdi>{label}</bdi>
      </span>
      <span className="h-1.5 overflow-hidden rounded-full bg-hover">
        <span
          className={cn("block h-full rounded-full", muted ? "bg-text-3" : "bg-linear-to-r from-siren-red to-siren-blue rtl:bg-linear-to-l")}
          style={{ width: `${Math.max(3, (count / max) * 100)}%` }}
        />
      </span>
      <span className="text-end font-mono text-small tnum text-text-2">{fmt(count)}</span>
    </li>
  );
}

/* ---------------------------------------------------------------- full list */

function LicensesDrawer({ open, onOpenChange }: { open: boolean; onOpenChange(v: boolean): void }) {
  const { t } = useTranslation();
  const { data } = useLicenses();
  const [query, setQuery] = useState("");
  const [eco, setEco] = useState<Ecosystem | "all">("all");
  const rows = useMemo(() => filterPackages(data?.packages ?? [], query, eco), [data, query, eco]);
  return (
    <Drawer
      open={open}
      onOpenChange={onOpenChange}
      title={t("about.oss.all")}
      description={t("about.oss.drawerLine", { count: data?.packages.length ?? 0 })}
      closeLabel={t("common.close")}
      width={560}
    >
      <div className="sticky top-0 z-10 -mx-6 flex flex-col gap-3 bg-glass-strong px-6 pb-3 backdrop-blur-xl">
        <Input icon={<Search />} value={query} onChange={(e) => setQuery(e.target.value)} placeholder={t("about.oss.search")} aria-label={t("about.oss.search")} />
        <Tabs
          value={eco}
          onValueChange={(v) => setEco(v as Ecosystem | "all")}
          items={[{ value: "all", label: t("about.oss.eco.all") }, ...ECOSYSTEMS.map((e) => ({ value: e, label: t(`about.oss.eco.${e}`) }))]}
        />
      </div>
      {rows.length === 0 ? (
        <p className="py-10 text-center text-small text-text-3">{t("about.oss.empty")}</p>
      ) : (
        <ul className="flex flex-col" data-testid="about-licenses-list">
          {rows.map((p) => (
            <li key={`${p.ecosystem}:${p.name}@${p.version}`} className="flex items-center gap-3 border-b border-line py-2.5 last:border-b-0">
              <div className="flex min-w-0 flex-1 flex-col">
                <span className="truncate text-body text-text">
                  <bdi>{p.name}</bdi>
                </span>
                <span className="font-mono text-micro text-text-3">{p.version}</span>
              </div>
              <span className="max-w-[220px] truncate font-mono text-small text-text-2" dir="ltr" title={p.license}>
                {normalizeLicense(p.license)}
              </span>
            </li>
          ))}
        </ul>
      )}
    </Drawer>
  );
}
