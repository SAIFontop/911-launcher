import {
  ArrowDown,
  ArrowUp,
  Boxes,
  Download,
  FolderInput,
  MoreHorizontal,
  Palette,
  Plug,
  Search,
  ShieldAlert,
  Trash2,
  X,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import {
  Button,
  cn,
  Dialog,
  Drawer,
  EmptyState,
  IconButton,
  Input,
  Menu,
  MenuContent,
  MenuItem,
  MenuSeparator,
  MenuTrigger,
  Panel,
  SectionLabel,
  Skeleton,
  Tag,
  toast,
  Toggle,
  Tooltip,
} from "@/design";
import { modsApi } from "./api";
import { showError, useResource } from "./hooks";
import { useModsT } from "./i18n";
import { InstallDrawer } from "./InstallDrawer";
import type { ModFileRow, ModInfo } from "./ipc.gen";
import { CATEGORY_ICON, CATEGORY_TINT, PureDots } from "./parts";

function DropZone({ hover, onPath }: { hover: boolean; onPath: (p: string) => void }) {
  const { tm } = useModsT();
  const [path, setPath] = useState("");
  return (
    <Panel
      className={cn(
        "relative flex items-center gap-6 overflow-hidden px-8 py-7 transition-[box-shadow,border-color] duration-(--dur-base) ease-launch",
        "border border-dashed border-line-strong",
        hover && "border-siren-blue shadow-[0_0_0_1px_var(--color-siren-blue),0_0_40px_var(--color-siren-blue-glow)]",
      )}
      data-dropzone
    >
      <div
        aria-hidden
        className="pointer-events-none absolute inset-0 -z-10 opacity-60"
        style={{ background: "radial-gradient(600px 160px at 20% 0%, rgba(47,123,255,0.10), transparent 70%), radial-gradient(500px 160px at 90% 100%, rgba(255,45,85,0.08), transparent 70%)" }}
      />
      <span className="glass inline-flex size-16 shrink-0 items-center justify-center rounded-lg text-siren-blue [&_svg]:size-7 [&_svg]:stroke-[1.75]">
        <Download />
      </span>
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <span className="font-display text-h2 font-semibold tracking-[0.02em] text-text uppercase">{hover ? tm("drop.hover") : tm("drop.title")}</span>
        <span className="truncate text-small text-text-2">{tm("drop.line")}</span>
      </div>
      <form
        className="flex w-[380px] shrink-0 items-center gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          if (path.trim()) onPath(path.trim());
        }}
      >
        <Input value={path} onChange={(e) => setPath(e.target.value)} placeholder={tm("drop.path")} icon={<FolderInput />} aria-label={tm("drop.path")} />
        <Button type="submit" variant="secondary" disabled={!path.trim()}>
          {tm("drop.add")}
        </Button>
      </form>
    </Panel>
  );
}

function ModArt({ m }: { m: ModInfo }) {
  const Icon = m.kind === "plugin" ? Plug : m.kind === "graphics_preset" || m.kind === "graphics_edit" ? Palette : CATEGORY_ICON[m.category] ?? Boxes;
  const tint = CATEGORY_TINT[m.category];
  if (m.preview) return <img src={m.preview} alt="" className="h-28 w-full object-cover" />;
  return (
    <div
      className="relative flex h-28 w-full items-center justify-center overflow-hidden"
      style={{ background: `radial-gradient(120% 140% at 15% 0%, rgba(${tint},0.28), transparent 60%), linear-gradient(160deg, rgba(${tint},0.10), rgba(13,15,20,0.9))` }}
    >
      <div aria-hidden className="absolute inset-0 opacity-[0.07]" style={{ backgroundImage: "repeating-linear-gradient(135deg, #fff 0 1px, transparent 1px 12px)" }} />
      <Icon className="size-10 stroke-[1.25] text-text/70" />
    </div>
  );
}

function ModCard({
  m,
  rank,
  highlight,
  busy,
  onToggle,
  onMove,
  onFiles,
  onUninstall,
}: {
  m: ModInfo;
  rank: number;
  highlight: boolean;
  busy: boolean;
  onToggle: (on: boolean) => void;
  onMove: (dir: -1 | 1) => void;
  onFiles: () => void;
  onUninstall: () => void;
}) {
  const { tm } = useModsT();
  const danger = m.warnings.some((w) => w.severity === "danger");
  return (
    <Panel
      data-mod={m.id}
      className={cn(
        "group flex flex-col overflow-hidden transition-[box-shadow,opacity] duration-(--dur-base) ease-launch hover:shadow-[0_0_0_1px_var(--color-line-strong)]",
        !m.enabled && "opacity-70",
        highlight && "shadow-[0_0_0_1px_var(--color-warn),0_0_28px_rgba(255,176,32,0.18)]",
      )}
    >
      <div className="relative">
        <ModArt m={m} />
        <div className="absolute inset-x-0 bottom-0 h-12 bg-linear-to-t from-bg/90 to-transparent" />
        <span className="absolute start-3 top-3 rounded-sm bg-bg/70 px-1.5 py-0.5 font-mono text-small text-text-2 tnum backdrop-blur">#{rank}</span>
        <div className="absolute end-3 top-3 flex items-center gap-1.5">
          {m.temp_disabled && <Tag tone="warn">{tm("list.tempOff")}</Tag>}
          {m.conflicts > 0 && <Tag tone="warn">{tm("list.conflicts", { count: m.conflicts })}</Tag>}
          {danger && (
            <Tooltip content={tm("warn.plugin")}>
              <span>
                <Tag tone="danger" icon={<ShieldAlert />}>
                  {tm("kind.plugin")}
                </Tag>
              </span>
            </Tooltip>
          )}
        </div>
      </div>
      <div className="flex flex-col gap-3 px-4 pt-3 pb-4">
        <div className="flex items-start gap-3">
          <div className="flex min-w-0 flex-1 flex-col gap-0.5">
            <span className="truncate text-body font-semibold text-text" title={m.name}>
              {m.name}
            </span>
            <span className="truncate text-small text-text-3">
              {[m.version && `v${m.version}`, m.author && tm("list.by", { author: m.author }), tm("list.targets", { count: m.targets })].filter(Boolean).join(" · ")}
            </span>
          </div>
          <Toggle checked={m.enabled} disabled={busy} label={m.name} onCheckedChange={onToggle} />
        </div>
        <div className="flex items-center gap-2">
          <Tag>{tm(`kind.${m.kind}`)}</Tag>
          <Tag tone="blue">{tm(`category.${m.category}`)}</Tag>
          <span className="flex-1" />
          <PureDots compat={m.compat} />
          <Menu>
            <MenuTrigger asChild>
              <IconButton label={tm("list.more")} noTooltip>
                <MoreHorizontal />
              </IconButton>
            </MenuTrigger>
            <MenuContent align="end">
              <MenuItem icon={<ArrowUp />} onSelect={() => onMove(-1)}>
                {tm("list.up")}
              </MenuItem>
              <MenuItem icon={<ArrowDown />} onSelect={() => onMove(1)}>
                {tm("list.down")}
              </MenuItem>
              <MenuItem icon={<Boxes />} onSelect={onFiles}>
                {tm("list.files")}
              </MenuItem>
              <MenuSeparator />
              <MenuItem icon={<Trash2 />} tone="danger" onSelect={onUninstall}>
                {tm("list.uninstall")}
              </MenuItem>
            </MenuContent>
          </Menu>
        </div>
      </div>
    </Panel>
  );
}

function ReviewBanner({ mods, onToggle, onDone }: { mods: ModInfo[]; onToggle: (m: ModInfo, on: boolean) => void; onDone: () => void }) {
  const { tm, lang } = useModsT();
  const recent = [...mods].filter((m) => m.enabled).sort((a, b) => b.installed_at - a.installed_at).slice(0, 4);
  return (
    <Panel className="flex flex-col gap-4 px-6 py-5 shadow-[0_0_0_1px_var(--color-warn),0_0_40px_rgba(255,176,32,0.12)]" data-review>
      <div className="flex items-center gap-4">
        <span className="inline-flex size-10 items-center justify-center rounded-md bg-warn/15 text-warn [&_svg]:size-5">
          <ShieldAlert />
        </span>
        <div className="flex min-w-0 flex-1 flex-col">
          <span className="text-h2 font-semibold text-text">{tm("review.title")}</span>
          <span className="text-small text-text-2">{tm("review.line")}</span>
        </div>
        <Button variant="ghost" icon={<X />} onClick={onDone}>
          {tm("review.dismiss")}
        </Button>
      </div>
      <SectionLabel rule>{tm("review.recent")}</SectionLabel>
      <div className="grid grid-cols-2 gap-x-8 gap-y-2">
        {recent.map((m) => (
          <div key={m.id} className="flex items-center gap-3">
            <span className="min-w-0 flex-1 truncate text-body text-text">{m.name}</span>
            <span className="font-mono text-small text-text-3 tnum">{new Date(m.installed_at).toLocaleDateString(lang === "ar" ? "ar" : "en", { month: "short", day: "numeric" })}</span>
            <Toggle checked={m.enabled} label={m.name} onCheckedChange={(on) => onToggle(m, on)} />
          </div>
        ))}
      </div>
    </Panel>
  );
}

function FilesDrawer({ mod, onClose }: { mod: ModInfo | null; onClose: () => void }) {
  const { tm } = useModsT();
  const [rows, setRows] = useState<ModFileRow[] | null>(null);
  useEffect(() => {
    setRows(null);
    if (mod) modsApi().files(mod.id).then(setRows).catch(showError);
  }, [mod]);
  return (
    <Drawer open={mod != null} onOpenChange={(o) => !o && onClose()} title={mod?.name ?? ""} description={tm("list.filesTitle")} closeLabel={tm("install.close")} width={520}>
      <div className="flex flex-col divide-y divide-line">
        {rows == null
          ? Array.from({ length: 4 }, (_, i) => <Skeleton key={i} className="my-2 h-8" />)
          : rows.map((r) => (
              <div key={r.target} className="flex items-center gap-3 py-2.5">
                <Tag>{tm(r.target_kind === "xml_value" ? "conflicts.value" : r.target_kind === "file" ? "conflicts.file" : "conflicts.entry")}</Tag>
                <span className="min-w-0 flex-1 truncate font-mono text-small text-text-2" title={r.display}>
                  {r.display}
                </span>
              </div>
            ))}
      </div>
    </Drawer>
  );
}

export function InstalledTab({ review, onReviewDone }: { review: boolean; onReviewDone: () => void }) {
  const { tm } = useModsT();
  const api = modsApi();
  const mods = useResource(() => api.list(), [], true);
  const [hover, setHover] = useState(false);
  const [source, setSource] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [filesOf, setFilesOf] = useState<ModInfo | null>(null);
  const [confirm, setConfirm] = useState<ModInfo | null>(null);

  useEffect(() => {
    let un: (() => void) | undefined;
    let gone = false;
    void api
      .onDrop((e) => {
        if (e.type === "over") setHover(true);
        else if (e.type === "leave") setHover(false);
        else {
          setHover(false);
          if (e.paths[0]) setSource(e.paths[0]);
        }
      })
      .then((u) => (gone ? u() : (un = u)));
    return () => {
      gone = true;
      un?.();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const list = useMemo(() => {
    const q = query.trim().toLowerCase();
    return (mods.data ?? []).filter((m) => !q || m.name.toLowerCase().includes(q) || m.kind.includes(q) || m.category.includes(q));
  }, [mods.data, query]);

  const toggle = (m: ModInfo, on: boolean) => {
    setBusy(m.id);
    api
      .toggle(m.id, on)
      .then(() => {
        mods.reload();
        toast({ tone: "ok", title: on ? tm("list.enabled") : tm("list.disabled"), description: m.name });
      })
      .catch(showError)
      .finally(() => setBusy(null));
  };

  const move = (m: ModInfo, dir: -1 | 1) => {
    const ids = (mods.data ?? []).map((x) => x.id);
    const i = ids.indexOf(m.id);
    const j = i + dir;
    if (j < 0 || j >= ids.length) return;
    [ids[i], ids[j]] = [ids[j], ids[i]];
    api.setLoadOrder(ids).then(mods.setData).catch(showError);
  };

  const uninstall = (m: ModInfo) => {
    setConfirm(null);
    setBusy(m.id);
    api
      .uninstall(m.id)
      .then(() => {
        mods.reload();
        toast({ tone: "ok", title: tm("list.uninstalled"), description: m.name });
      })
      .catch(showError)
      .finally(() => setBusy(null));
  };

  return (
    <div className="flex flex-col gap-5">
      {review && mods.data && <ReviewBanner mods={mods.data} onToggle={toggle} onDone={onReviewDone} />}
      <DropZone hover={hover} onPath={setSource} />
      <div className="flex items-center gap-4">
        <SectionLabel className="flex-1" rule>
          {tm("tabs.installed")}
        </SectionLabel>
        <div className="w-64">
          <Input value={query} onChange={(e) => setQuery(e.target.value)} placeholder={tm("list.search")} icon={<Search />} aria-label={tm("list.search")} />
        </div>
      </div>
      {!mods.data ? (
        <div className="grid grid-cols-3 gap-4">
          {Array.from({ length: 6 }, (_, i) => (
            <Skeleton key={i} className="h-56" rounded="lg" />
          ))}
        </div>
      ) : mods.data.length === 0 ? (
        <EmptyState icon={<Boxes />} title={tm("list.empty")} line={tm("list.emptyLine")} />
      ) : (
        <div className="grid grid-cols-3 gap-4">
          {list.map((m) => (
            <ModCard
              key={m.id}
              m={m}
              rank={(mods.data ?? []).indexOf(m) + 1}
              highlight={review && m.enabled && [...mods.data!].filter((x) => x.enabled).sort((a, b) => b.installed_at - a.installed_at).slice(0, 4).includes(m)}
              busy={busy != null}
              onToggle={(on) => toggle(m, on)}
              onMove={(d) => move(m, d)}
              onFiles={() => setFilesOf(m)}
              onUninstall={() => setConfirm(m)}
            />
          ))}
        </div>
      )}
      <InstallDrawer source={source} onClose={() => setSource(null)} onInstalled={() => mods.reload()} />
      <FilesDrawer mod={filesOf} onClose={() => setFilesOf(null)} />
      <Dialog
        open={confirm != null}
        onOpenChange={(o) => !o && setConfirm(null)}
        title={tm("list.confirmUninstall", { name: confirm?.name ?? "" })}
        description={tm("list.confirmLine")}
        closeLabel={tm("install.cancel")}
        footer={
          <>
            <Button variant="ghost" onClick={() => setConfirm(null)}>
              {tm("install.cancel")}
            </Button>
            <Button variant="danger" icon={<Trash2 />} onClick={() => confirm && uninstall(confirm)}>
              {tm("list.uninstall")}
            </Button>
          </>
        }
      />
    </div>
  );
}
