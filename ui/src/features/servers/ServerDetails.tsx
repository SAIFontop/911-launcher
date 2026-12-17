import { useNavigate } from "@tanstack/react-router";
import { Copy, Hourglass, MoreHorizontal, Play, ShieldAlert, Star, Users } from "lucide-react";
import { useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import {
  Button,
  Chart,
  DataTable,
  Drawer,
  EmptyState,
  IconButton,
  LiveDot,
  Menu,
  MenuContent,
  MenuItem,
  MenuTrigger,
  SectionLabel,
  Select,
  ServerArt,
  Skeleton,
  StatusPill,
  TabPanel,
  Tabs,
  Tag,
  cn,
  toast,
} from "@/design";
import { usePrefs } from "@/app/store";
import { usePlaySession } from "@/features/play/session";
import { displayName, pingLevel } from "@/lib/format";
import { commands, type HistoryRange, type Server, type ServerView } from "./api";
import { connectCommand, errorKey, samplesToSeries } from "./adapt";
import { PeakGrid } from "./PeakGrid";
import { useChanges, useHistory, usePlayers, useQueue, useResources, useServerDetail, useToggleFavorite } from "./queries";
import { rememberServer } from "./source";

type TabId = "overview" | "players" | "resources" | "history" | "changes";
const TABS: TabId[] = ["overview", "players", "resources", "history", "changes"];
const PING_TEXT = { ok: "text-ok", warn: "text-warn", danger: "text-danger", unknown: "text-text-3" } as const;

function Row({ label, children, mono }: { label: ReactNode; children: ReactNode; mono?: boolean }) {
  return (
    <div className="flex min-h-9 items-center justify-between gap-4 border-b border-line py-1.5 last:border-b-0">
      <span className="shrink-0 text-body text-text-2">{label}</span>
      <span className={cn("min-w-0 truncate text-end text-body text-text", mono && "font-mono tnum")}>{children}</span>
    </div>
  );
}

const dash = "—";
const isLogEndpoint = (k: ServerView["known_endpoints"][number]) => k.source === "log";

interface ServerDetailsProps {
  serverKey: string | null;
  /** List data shown while the details load. */
  preview: { name: string; color: string; bannerUrl: string | null } | null;
  onClose(): void;
}

/**
 * Details drawer (DESIGN.md §9): everything about one server + PLAY.
 * Built from design primitives; `design/ServerDrawer` has no room for the tabs this page needs.
 */
export function ServerDetails({ serverKey, preview, onClose }: ServerDetailsProps) {
  const { t } = useTranslation();
  const [tab, setTab] = useState<TabId>("overview");
  const detail = useServerDetail(serverKey);
  const v = detail.data;
  const s = v?.server;
  const name = s ? displayName({ project_name: s.project_name ?? null, name_plain: s.name_plain }) : (preview?.name ?? "");
  const color = v?.color ?? preview?.color ?? "#2F7BFF";

  return (
    <Drawer
      open={!!serverKey}
      onOpenChange={(o) => {
        if (!o) {
          onClose();
          setTab("overview");
        }
      }}
      closeLabel={t("common.close")}
      width={540}
      title={name}
      description={s?.description ?? undefined}
      header={
        <div className="relative h-40 shrink-0">
          {serverKey && <ServerArt seed={serverKey} color={color} bannerUrl={s?.banner_url ?? preview?.bannerUrl ?? null} />}
          <div className="absolute inset-0 bg-linear-to-t from-glass-strong to-transparent" />
        </div>
      }
      footer={serverKey ? <Footer serverKey={serverKey} view={v} name={name} onClose={onClose} /> : null}
    >
      {serverKey && (
        <Tabs value={tab} onValueChange={(x) => setTab(x as TabId)} items={TABS.map((id) => ({ value: id, label: t(`srv.tab.${id}`) }))}>
          <div className="pt-5">
            <TabPanel value="overview">{v ? <Overview v={v} /> : <DetailSkeleton error={detail.error} />}</TabPanel>
            <TabPanel value="players">
              <Players serverKey={serverKey} on={tab === "players"} />
            </TabPanel>
            <TabPanel value="resources">
              <Resources serverKey={serverKey} on={tab === "resources"} />
            </TabPanel>
            <TabPanel value="history">
              <History serverKey={serverKey} on={tab === "history"} />
            </TabPanel>
            <TabPanel value="changes">
              <Changes serverKey={serverKey} on={tab === "changes"} />
            </TabPanel>
          </div>
        </Tabs>
      )}
    </Drawer>
  );
}

function DetailSkeleton({ error }: { error: unknown }) {
  const { t } = useTranslation();
  if (error) return <p className="text-body text-danger">{t(errorKey(error))}</p>;
  return (
    <div className="flex flex-col gap-3">
      {Array.from({ length: 8 }, (_, i) => (
        <Skeleton key={i} className="h-7" />
      ))}
    </div>
  );
}

function Footer({ serverKey, view, name, onClose }: { serverKey: string; view: ServerView | undefined; name: string; onClose(): void }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const selectServer = usePrefs((st) => st.selectServer);
  const profile = usePrefs((st) => st.profileByServer[serverKey] ?? null);
  const session = usePlaySession();
  const fav = useToggleFavorite();
  const queue = useQueue();
  const favorite = view?.favorite ?? false;
  const s = view?.server;
  const full = !!s && s.max_clients > 0 && s.clients >= s.max_clients;
  const queuing = queue.status?.key === serverKey && (queue.status.state === "waiting" || queue.status.state === "joining");
  const busy = session.state.phase !== "ready";

  const play = () => {
    rememberServer(serverKey);
    selectServer(serverKey);
    session.play({ serverKey, serverName: name, profileId: view?.profile_id ?? profile });
    onClose();
    void navigate({ to: "/" });
  };

  const copy = async () => {
    try {
      const target = await commands.joinTarget(serverKey);
      await navigator.clipboard.writeText(connectCommand(target));
      toast({ tone: "ok", title: t("toast.copied") });
    } catch (e) {
      toast({ tone: "danger", title: t(errorKey(e)) });
    }
  };

  return (
    <>
      <Button
        variant="primary"
        size="lg"
        icon={<Play className="fill-current" />}
        onClick={play}
        disabled={busy}
        className="flex-1 font-display tracking-[0.08em] uppercase"
      >
        {t("play.button.play")}
      </Button>
      {(full || queuing) && (
        <Button
          variant="secondary"
          size="lg"
          icon={<Hourglass />}
          onClick={() => (queuing ? queue.cancel.mutate() : queue.start.mutate(serverKey))}
        >
          {queuing && queue.status
            ? t("srv.queue.progress", { clients: queue.status.clients ?? "?", max: queue.status.max_clients ?? "?" })
            : t("srv.queue.start")}
        </Button>
      )}
      <IconButton
        label={favorite ? t("srv.favorite.remove") : t("srv.favorite.add")}
        active={favorite}
        onClick={() => fav.mutate({ key: serverKey, on: !favorite })}
        tooltipSide="top"
      >
        <Star className={cn(favorite && "fill-current text-warn")} />
      </IconButton>
      <Menu>
        <MenuTrigger asChild>
          <IconButton label={t("srv.more")} tooltipSide="top">
            <MoreHorizontal />
          </IconButton>
        </MenuTrigger>
        <MenuContent align="end" side="top">
          <MenuItem icon={<Copy />} onSelect={() => void copy()}>
            {t("srv.copyConnect")}
          </MenuItem>
          {queuing && (
            <MenuItem icon={<Hourglass />} onSelect={() => queue.cancel.mutate()}>
              {t("srv.queue.cancel")}
            </MenuItem>
          )}
        </MenuContent>
      </Menu>
    </>
  );
}

function Overview({ v }: { v: ServerView }) {
  const { t } = useTranslation();
  const s = v.server;
  const lvl = pingLevel(v.ping_ms ?? null);
  const full = s.max_clients > 0 && s.clients >= s.max_clients;
  const ep = s.endpoint;
  const hidden = ep && (ep.kind === "relay" || ep.kind === "cdn_proxy") && ep.source === "api";
  const fwLabel = s.framework === "Unknown" ? t("srv.fw.Unknown") : s.framework;
  return (
    <div className="flex flex-col gap-6">
      <div className="flex flex-wrap items-center gap-2">
        <StatusPill tone={full ? "warn" : "ok"} pulse={!full}>
          {full ? t("play.full") : t("play.live")}
        </StatusPill>
        {s.allowlisted && <Tag tone="blue">{t("srv.allowlisted")}</Tag>}
        {s.tags.slice(0, 10).map((tag) => (
          <Tag key={tag}>{tag}</Tag>
        ))}
      </div>

      <div className="flex flex-col gap-2">
        <SectionLabel>{t("server.overview")}</SectionLabel>
        <div className="flex flex-col">
          <Row label={t("server.players")} mono>
            <span className="inline-flex items-center gap-2">
              <LiveDot tone={full ? "warn" : "ok"} />
              {s.clients} / {s.max_clients}
            </span>
          </Row>
          <Row label={t("server.ping")} mono>
            <span className={PING_TEXT[lvl]}>{v.ping_ms == null ? dash : t("play.ping", { ms: v.ping_ms })}</span>
          </Row>
          <Row label={t("server.framework")}>
            {fwLabel}
            <span className="ms-2 text-small text-text-3">{t(`srv.fwSource.${s.framework_source}`)}</span>
          </Row>
          <Row label={t("srv.anticheat")}>{s.anticheat.length ? s.anticheat.join(", ") : s.details_at ? t("srv.none") : dash}</Row>
          <Row label={t("server.build")} mono>
            {s.enforce_build ?? dash}
          </Row>
          <Row label={t("server.pureLevel")} mono>
            {s.pure_level ?? dash}
          </Row>
          <Row label={t("server.onesync")}>{s.onesync == null ? dash : s.onesync ? t("common.on") : t("common.off")}</Row>
          <Row label={t("srv.locale")} mono>
            {s.locale ?? dash}
          </Row>
          <Row label={t("srv.version")} mono>
            {s.server_version ?? dash}
          </Row>
          <Row label={t("srv.owner")}>{s.owner_name ?? dash}</Row>
          <Row label={t("srv.upvotes")} mono>
            {s.upvote_power}
          </Row>
        </div>
      </div>

      <Connection s={s} known={v.known_endpoints} hidden={!!hidden} />
    </div>
  );
}

function Connection({ s, known, hidden }: { s: Server; known: ServerView["known_endpoints"]; hidden: boolean }) {
  const { t } = useTranslation();
  const ep = s.endpoint;
  const fromLog = known.filter(isLogEndpoint);
  return (
    <div className="flex flex-col gap-2">
      <SectionLabel>{t("server.connection")}</SectionLabel>
      <div className="flex flex-col">
        <Row label={t("server.address")} mono>
          {ep?.address ?? dash}
        </Row>
        <Row label={t("server.endpointKind")}>{ep ? t(`server.kind.${ep.kind}`) : dash}</Row>
        {ep?.provider && <Row label={t("srv.provider")}>{ep.provider}</Row>}
        {ep?.kind === "direct" && ep.asn_org && (
          <Row label={t("srv.network")}>
            {ep.asn_org}
            {ep.asn && <span className="ms-2 font-mono text-small text-text-3">{ep.asn}</span>}
          </Row>
        )}
        <Row label={t("server.country")} mono>
          {s.country ?? dash}
        </Row>
        {ep && <Row label={t("srv.source.label")}>{t(`srv.source.${ep.source}`)}</Row>}
      </div>
      {hidden && (
        <p className="flex items-start gap-2 text-small text-text-3">
          <ShieldAlert size={14} strokeWidth={1.75} className="mt-0.5 shrink-0" />
          {t("srv.hidden")}
        </p>
      )}
      {fromLog.length > 0 && (
        <div className="flex flex-col gap-1 pt-2">
          <span className="text-small text-text-2">{t("srv.knownEndpoints")}</span>
          <div className="flex flex-wrap gap-1.5">
            {fromLog.map((k) => (
              <Tag key={k.endpoint} mono>
                {k.endpoint}
              </Tag>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}

function Players({ serverKey, on }: { serverKey: string; on: boolean }) {
  const { t } = useTranslation();
  const q = usePlayers(serverKey, on);
  if (q.isLoading) return <DetailSkeleton error={null} />;
  if (q.error || !q.data?.length)
    return <EmptyState icon={<Users />} title={t("srv.players.empty")} line={q.error ? t(errorKey(q.error)) : t("srv.players.emptyLine")} />;
  return (
    <DataTable
      rows={q.data.map((p, i) => ({ ...p, row: i }))}
      rowKey={(p) => String(p.row)}
      maxHeight={420}
      columns={[
        { key: "id", header: t("srv.players.id"), cell: (p) => p.id, mono: true, width: "64px" },
        { key: "name", header: t("srv.players.name"), cell: (p) => <span className="text-text">{p.name}</span> },
        {
          key: "ping",
          header: t("srv.players.ping"),
          align: "end",
          mono: true,
          cell: (p) => <span className={PING_TEXT[pingLevel(p.ping)]}>{p.ping}</span>,
        },
      ]}
    />
  );
}

function Resources({ serverKey, on }: { serverKey: string; on: boolean }) {
  const { t } = useTranslation();
  const q = useResources(serverKey, on);
  if (q.isLoading) return <DetailSkeleton error={null} />;
  if (q.error || !q.data?.total)
    return <EmptyState icon={<Users />} title={t("srv.tab.resources")} line={q.error ? t(errorKey(q.error)) : t("srv.resources.emptyLine")} />;
  return (
    <div className="flex flex-col gap-5">
      <span className="text-small text-text-2">{t("srv.resources.total", { total: q.data.total })}</span>
      {q.data.groups.map((g) => (
        <div key={g.kind} className="flex flex-col gap-2">
          <SectionLabel trailing={<span className="font-mono text-micro text-text-3 tnum">{g.names.length}</span>}>{t(`srv.group.${g.kind}`)}</SectionLabel>
          <div className="flex flex-wrap gap-1.5">
            {g.names.map((n) => (
              <Tag key={n} mono tone={g.kind === "anticheat" ? "warn" : g.kind === "framework" ? "accent" : "neutral"}>
                {n}
              </Tag>
            ))}
          </div>
        </div>
      ))}
    </div>
  );
}

function History({ serverKey, on }: { serverKey: string; on: boolean }) {
  const { t } = useTranslation();
  const [range, setRange] = useState<HistoryRange>("week");
  const q = useHistory(serverKey, range, on);
  const fav = useToggleFavorite();
  if (q.isLoading) return <DetailSkeleton error={null} />;
  const samples = q.data?.samples ?? [];
  const rangeSelect = (
    <Select
      value={range}
      onValueChange={(r) => setRange(r as HistoryRange)}
      label={t("srv.tab.history")}
      options={(["day", "week", "month"] as const).map((r) => ({ value: r, label: t(`srv.history.range.${r}`) }))}
      className="h-8 w-32 min-w-0"
    />
  );
  if (!samples.length)
    return (
      <EmptyState
        icon={<Star />}
        title={t("srv.history.empty")}
        line={t("srv.history.emptyLine")}
        action={
          <Button variant="secondary" icon={<Star />} onClick={() => fav.mutate({ key: serverKey, on: true })}>
            {t("srv.favorite.add")}
          </Button>
        }
      />
    );
  return (
    <div className="flex flex-col gap-6">
      <div className="flex flex-col gap-2">
        <SectionLabel trailing={<span className="ms-auto">{rangeSelect}</span>}>{t("srv.history.players")}</SectionLabel>
        <Chart data={samplesToSeries(samples)} series={[{ label: t("srv.history.players"), tone: "accent", fill: true }]} height={180} />
      </div>
      <div className="flex flex-col gap-2">
        <SectionLabel>{t("srv.history.peak")}</SectionLabel>
        <PeakGrid peak={q.data?.peak ?? []} peakSlot={q.data?.peak_slot ?? null} />
      </div>
    </div>
  );
}

function Changes({ serverKey, on }: { serverKey: string; on: boolean }) {
  const { t, i18n } = useTranslation();
  const q = useChanges(serverKey, on);
  if (q.isLoading) return <DetailSkeleton error={null} />;
  if (!q.data?.length) return <EmptyState icon={<Hourglass />} title={t("srv.changes.empty")} line={t("srv.changes.emptyLine")} />;
  const fmt = new Intl.DateTimeFormat(i18n.language, { dateStyle: "medium", timeStyle: "short" });
  return (
    <div className="flex flex-col">
      {q.data.map((c) => (
        <div key={`${c.at}-${c.field}`} className="flex flex-col gap-1 border-b border-line py-3 last:border-b-0">
          <div className="flex items-center justify-between gap-3">
            <span className="text-body text-text">{t(`srv.field.${c.field}`)}</span>
            <span className="font-mono text-small text-text-3 tnum">{fmt.format(new Date(c.at))}</span>
          </div>
          <div className="flex flex-wrap items-center gap-2 font-mono text-small">
            <span className="text-text-3 line-through">{c.old ?? dash}</span>
            <span className="text-text-3">→</span>
            <span className="text-text">{c.new ?? dash}</span>
          </div>
        </div>
      ))}
    </div>
  );
}
