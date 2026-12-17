import { Bell, Blocks, Gauge, Play, Radar, Search, Settings, Trash2, Wrench } from "lucide-react";
import { useMemo, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useProfiles, useServers } from "@/lib/data";
import { MOCK_SERVERS } from "@/lib/mock/servers";
import { mockReadiness } from "@/lib/mock/misc";
import { displayName } from "@/lib/format";
import type { ServerSummary } from "@/lib/models";
import {
  AddCard,
  Button,
  Chart,
  CommandPalette,
  DataTable,
  Dialog,
  Drawer,
  EmptyState,
  HeroBackdrop,
  IconButton,
  Input,
  Kbd,
  LiveDot,
  PageHeader,
  Panel,
  PlayButton,
  PreflightPanel,
  ProfileSwitcher,
  RailItem,
  SectionLabel,
  Select,
  ServerCard,
  ServerDrawer,
  ServerHero,
  SirenEdge,
  Skeleton,
  StatusPill,
  Tabs,
  Tag,
  toast,
  Toggle,
  ValueEditor,
  type Column,
  type PreflightLine,
} from "..";

const TOKENS = [
  "bg",
  "bg-raised",
  "glass",
  "glass-strong",
  "line",
  "line-strong",
  "text",
  "text-2",
  "text-3",
  "siren-red",
  "siren-blue",
  "ok",
  "warn",
  "danger",
];

function Block({ title, children, className }: { title: string; children: ReactNode; className?: string }) {
  return (
    <section className="flex flex-col gap-4">
      <SectionLabel rule>{title}</SectionLabel>
      <div className={className}>{children}</div>
    </section>
  );
}

export function DesignGallery() {
  const { t } = useTranslation();
  const servers = useServers();
  const profiles = useProfiles();
  const entry: ServerSummary = servers.data?.[0] ?? MOCK_SERVERS[0];
  const [profile, setProfile] = useState("cinematic");
  const [toggle, setToggle] = useState(true);
  const [tab, setTab] = useState("a");
  const [sel, setSel] = useState("balanced");
  const [fov, setFov] = useState(62);
  const [lod, setLod] = useState(1.8);
  const [drawer, setDrawer] = useState(false);
  const [dialog, setDialog] = useState(false);
  const [palette, setPalette] = useState(false);
  const [serverDrawer, setServerDrawer] = useState(false);
  const [selectedCard, setSelectedCard] = useState(MOCK_SERVERS[0].server.key);

  const readiness = mockReadiness(entry, undefined);
  const lines: PreflightLine[] = readiness.map((r) => ({ id: r.id, label: t(`ready.${r.id}.label`), status: r.status === "unknown" ? "pending" : r.status }));
  const warnLines: PreflightLine[] = lines.map((l) => (l.id === "vram" ? { ...l, status: "warn" } : l.id === "crashes" ? { ...l, status: "danger" } : l));
  const busyLines: PreflightLine[] = readiness.map((r, i) => ({
    id: r.id,
    label: t(`ready.${r.id}.label`),
    status: i < 2 ? "ok" : i === 2 ? "checking" : "pending",
  }));

  const chartData = useMemo(() => {
    const xs = Array.from({ length: 120 }, (_, i) => i);
    const a = xs.map((i) => 8 + Math.sin(i / 7) * 1.4 + (i % 17 === 0 ? 6 : 0) + Math.cos(i / 3) * 0.6);
    const b = xs.map((i) => 11 + Math.sin(i / 9) * 1.1 + Math.cos(i / 4) * 0.5);
    return [xs, a, b] as [number[], number[], number[]];
  }, []);

  const columns: Column<ServerSummary>[] = [
    { key: "name", header: t("gallery.table.name"), cell: (r) => <span className="text-text">{displayName(r.server)}</span> },
    { key: "fw", header: t("server.framework"), cell: (r) => r.server.framework },
    { key: "players", header: t("server.players"), mono: true, align: "end", cell: (r) => `${r.server.clients}/${r.server.max_clients}` },
    { key: "ping", header: t("server.ping"), mono: true, align: "end", cell: (r) => t("play.ping", { ms: r.ping_ms }) },
  ];

  return (
    <div className="h-full overflow-y-auto">
      <PageHeader
        icon={<Blocks />}
        title={t("gallery.title")}
        description={t("gallery.description")}
        art={{ seed: entry.server.key, color: entry.color }}
        tools={
          <>
            <Button variant="ghost" icon={<Search />} onClick={() => setPalette(true)}>
              {t("gallery.openPalette")}
            </Button>
          </>
        }
      />
      <div className="flex flex-col gap-12 px-10 pt-8 pb-16">
        <Block title={t("gallery.colors")} className="grid grid-cols-7 gap-3">
          {TOKENS.map((tk) => (
            <div key={tk} className="flex flex-col gap-2">
              <div className="h-14 rounded-md border border-line" style={{ background: `var(--color-${tk})` }} />
              <span className="font-mono text-micro text-text-2">--{tk}</span>
            </div>
          ))}
        </Block>

        <Block title={t("gallery.type")} className="flex flex-col gap-3">
          <span className="font-display text-display font-bold tracking-[0.02em] uppercase">{displayName(entry.server)}</span>
          <span className="font-display text-h1 font-bold uppercase">{t("nav.servers")}</span>
          <span className="text-h2 font-semibold">{t("gallery.sample.h2")}</span>
          <span className="text-body text-text-2">{t("gallery.sample.body")}</span>
          <span className="text-small text-text-3">{t("gallery.sample.small")}</span>
          <span className="text-micro font-semibold tracking-[0.06em] text-text-2 uppercase">{t("play.favorites")}</span>
          <span className="font-mono text-body">203.0.113.77:30120 · 3258 · 42 ms</span>
          <span lang="ar" className="text-h2 font-semibold" style={{ fontFamily: "var(--font-sans)" }}>
            {t("gallery.sample.arabic")}
          </span>
        </Block>

        <Block title={t("gallery.buttons")} className="flex flex-col gap-4">
          <div className="flex flex-wrap items-center gap-3">
            <Button variant="primary" icon={<Play className="fill-current" />}>
              {t("play.button.play")}
            </Button>
            <Button variant="secondary" icon={<Wrench />}>
              {t("gallery.sample.repair")}
            </Button>
            <Button variant="ghost">{t("common.cancel")}</Button>
            <Button variant="danger" icon={<Trash2 />}>
              {t("gallery.sample.delete")}
            </Button>
            <Button variant="secondary" disabled>
              {t("gallery.disabled")}
            </Button>
          </div>
          <div className="flex flex-wrap items-center gap-3">
            <Button size="sm">{t("gallery.size.sm")}</Button>
            <Button size="md">{t("gallery.size.md")}</Button>
            <Button size="lg">{t("gallery.size.lg")}</Button>
            <span className="mx-3 h-8 w-px bg-line" />
            <IconButton label={t("titlebar.notifications")}>
              <Bell strokeWidth={1.75} />
            </IconButton>
            <IconButton label={t("nav.settings")} active>
              <Settings strokeWidth={1.75} />
            </IconButton>
            <IconButton label={t("gallery.sample.delete")} tone="danger">
              <Trash2 strokeWidth={1.75} />
            </IconButton>
          </div>
        </Block>

        <Block title={t("gallery.playButton")} className="flex flex-wrap gap-6">
          <PlayButton state="ready" />
          <PlayButton state="checking" progress={0.22} stepLabel={t("preflight.step.build")} />
          <PlayButton state="applying" progress={0.55} stepLabel={t("preflight.step.profile")} />
          <PlayButton state="launching" progress={0.86} stepLabel={t("preflight.step.launch")} />
          <PlayButton state="running" runningSince={Date.now() - 754_000} />
          <PlayButton state="ready" disabled />
        </Block>

        <Block title={t("gallery.tags")} className="flex flex-wrap items-center gap-3">
          <Tag tone="ok">
            <LiveDot />
            {t("play.live")}
          </Tag>
          <Tag mono>187 / 256</Tag>
          <Tag mono tone="warn">
            {t("play.ping", { ms: 96 })}
          </Tag>
          <Tag tone="danger">{t("ready.crashes.label")}</Tag>
          <Tag tone="blue">{t("server.kind.relay")}</Tag>
          <StatusPill tone="ok" pulse>
            {t("gallery.status.online")}
          </StatusPill>
          <StatusPill tone="warn">{t("gallery.status.outdated")}</StatusPill>
          <StatusPill tone="danger">{t("gallery.status.blocked")}</StatusPill>
          <span className="flex items-center gap-1">
            <Kbd>Ctrl</Kbd>
            <Kbd>K</Kbd>
          </span>
        </Block>

        <Block title={t("gallery.rail")} className="flex gap-6">
          <div className="flex w-[72px] flex-col gap-1 rounded-lg border border-line bg-bg-raised py-3">
            <RailItem label={t("nav.play")} icon={<Play />} active />
            <RailItem label={t("nav.servers")} icon={<Radar />} />
            <RailItem label={t("nav.performance")} icon={<Gauge />} badge />
            <RailItem label={t("nav.settings")} icon={<Settings />} />
          </div>
        </Block>

        <Block title={t("gallery.hero")}>
          <div className="relative h-[420px] overflow-hidden rounded-xl border border-line">
            <HeroBackdrop entry={entry} />
            <SirenEdge />
            <div className="relative z-10 flex h-full items-end gap-8 p-10">
              <ServerHero
                entry={entry}
                className="flex-1"
                actions={
                  <>
                    <PlayButton state="ready" />
                    <ProfileSwitcher profiles={profiles.data ?? []} value={profile} onValueChange={setProfile} />
                  </>
                }
              />
              <PreflightPanel title={t("ready.title")} tone="ok" lines={lines} />
            </div>
          </div>
        </Block>

        <Block title={t("gallery.preflight")} className="flex flex-wrap items-start gap-6">
          <PreflightPanel title={t("ready.titleWarn", { count: 2 })} tone="danger" lines={warnLines} />
          <PreflightPanel title={t("play.phase.checking")} tone="busy" lines={busyLines} />
          <PreflightPanel title={t("ready.title")} tone="busy" lines={null} />
        </Block>

        <Block title={t("gallery.cards")} className="flex flex-col gap-6">
          <div className="flex flex-wrap gap-3">
            {MOCK_SERVERS.slice(0, 3).map((e) => (
              <ServerCard key={e.server.key} entry={e} selected={selectedCard === e.server.key} onSelect={() => setSelectedCard(e.server.key)} />
            ))}
            <AddCard label={t("play.add")} />
          </div>
          <div className="grid grid-cols-3 gap-4">
            {MOCK_SERVERS.slice(3, 6).map((e) => (
              <ServerCard key={e.server.key} entry={e} size="large" onSelect={() => setServerDrawer(true)} />
            ))}
          </div>
        </Block>

        <Block title={t("gallery.controls")} className="grid grid-cols-2 gap-6">
          <Panel className="flex flex-col gap-6 p-6">
            <div className="flex items-center gap-4">
              <Toggle checked={toggle} onCheckedChange={setToggle} label={t("gallery.toggle")} />
              <Toggle checked={false} onCheckedChange={() => {}} label={t("gallery.toggle")} />
              <Toggle checked disabled onCheckedChange={() => {}} label={t("gallery.toggle")} />
            </div>
            <Select
              value={sel}
              onValueChange={setSel}
              label={t("play.profile")}
              options={(profiles.data ?? []).map((p) => ({ value: p.id, label: p.name }))}
            />
            <Input icon={<Search />} placeholder={t("titlebar.search")} />
            <Input placeholder={t("gallery.invalid")} invalid defaultValue="fivem://connect/???" />
          </Panel>
          <Panel className="flex flex-col gap-6 p-6">
            <Tabs
              value={tab}
              onValueChange={setTab}
              items={[
                { value: "a", label: t("server.overview") },
                { value: "b", label: t("server.players") },
                { value: "c", label: t("server.resources") },
              ]}
            />
            <ValueEditor
              label={t("gallery.fov")}
              value={fov}
              onValueChange={setFov}
              min={30}
              max={120}
              safe={[50, 90]}
              defaultValue={62}
              unit="°"
              resetLabel={t("common.reset")}
              outsideLabel={t("gallery.outside")}
            />
            <ValueEditor
              label={t("gallery.lod")}
              value={lod}
              onValueChange={setLod}
              min={0.5}
              max={4}
              step={0.1}
              decimals={1}
              safe={[0.8, 2.2]}
              defaultValue={1.8}
              resetLabel={t("common.reset")}
              outsideLabel={t("gallery.outside")}
            />
          </Panel>
        </Block>

        <Block title={t("gallery.overlays")} className="flex flex-wrap gap-3">
          <Button onClick={() => setDrawer(true)}>{t("gallery.openDrawer")}</Button>
          <Button onClick={() => setServerDrawer(true)}>{t("gallery.openServerDrawer")}</Button>
          <Button onClick={() => setDialog(true)}>{t("gallery.openDialog")}</Button>
          <Button onClick={() => setPalette(true)}>{t("gallery.openPalette")}</Button>
          <Button onClick={() => toast({ tone: "ok", title: t("toast.launched", { server: displayName(entry.server) }), description: t("toast.launchedLine") })}>
            {t("gallery.toast.ok")}
          </Button>
          <Button onClick={() => toast({ tone: "warn", title: t("ready.vram.label"), description: t("ready.vram.warn", { used: 7.1, total: 8 }) })}>
            {t("gallery.toast.warn")}
          </Button>
          <Button onClick={() => toast({ tone: "danger", title: t("toast.failed"), description: t("preflight.step.launch") })}>
            {t("gallery.toast.danger")}
          </Button>
          <Button onClick={() => toast({ tone: "info", title: t("toast.exited"), description: t("toast.exitedLine") })}>
            {t("gallery.toast.info")}
          </Button>
        </Block>

        <Block title={t("gallery.loading")} className="flex items-center gap-4">
          <Skeleton className="h-[120px] w-[240px]" rounded="lg" />
          <div className="flex flex-1 flex-col gap-3">
            <Skeleton className="h-4 w-2/3" rounded="sm" />
            <Skeleton className="h-4 w-1/2" rounded="sm" />
            <Skeleton className="h-4 w-1/3" rounded="sm" />
          </div>
        </Block>

        <Block title={t("gallery.empty")}>
          <Panel>
            <EmptyState
              icon={<Radar />}
              title={t("pages.servers.emptyTitle")}
              line={t("pages.servers.emptyLine")}
              action={<Button icon={<Play />}>{t("pages.backToPlay")}</Button>}
            />
          </Panel>
        </Block>

        <Block title={t("gallery.table.title")}>
          <DataTable columns={columns} rows={MOCK_SERVERS} rowKey={(r) => r.server.key} onRowClick={() => setServerDrawer(true)} />
        </Block>

        <Block title={t("gallery.chart")}>
          <Panel className="p-5">
            <Chart
              data={chartData}
              unit=" ms"
              series={[
                { label: t("gallery.frametime"), tone: "accent", fill: true },
                { label: t("gallery.baseline"), tone: "blue" },
              ]}
              height={220}
            />
          </Panel>
        </Block>
      </div>

      <Drawer
        open={drawer}
        onOpenChange={setDrawer}
        title={t("ready.vram.label")}
        description={t("ready.vram.warn", { used: 7.1, total: 8 })}
        closeLabel={t("common.close")}
        footer={<Button className="flex-1">{t("ready.open", { section: t("nav.performance") })}</Button>}
      >
        <p className="text-body text-text-2">{t("ready.vram.why")}</p>
      </Drawer>
      <Dialog
        open={dialog}
        onOpenChange={setDialog}
        title={t("gallery.dialog.title")}
        description={t("gallery.dialog.line")}
        closeLabel={t("common.close")}
        footer={
          <>
            <Button variant="ghost" onClick={() => setDialog(false)}>
              {t("common.cancel")}
            </Button>
            <Button variant="danger" onClick={() => setDialog(false)}>
              {t("gallery.sample.delete")}
            </Button>
          </>
        }
      />
      <ServerDrawer entry={MOCK_SERVERS[3]} open={serverDrawer} onOpenChange={setServerDrawer} onPlay={() => setServerDrawer(false)} />
      <CommandPalette
        open={palette}
        onOpenChange={setPalette}
        placeholder={t("palette.placeholder")}
        emptyLabel={t("palette.empty")}
        hints={{ navigate: t("palette.hint.navigate"), select: t("palette.hint.select"), close: t("palette.hint.close") }}
        groups={[
          {
            id: "srv",
            label: t("palette.groups.servers"),
            items: MOCK_SERVERS.map((s) => ({ id: s.server.key, label: displayName(s.server), icon: <Radar />, onSelect: () => {} })),
          },
        ]}
      />
    </div>
  );
}
