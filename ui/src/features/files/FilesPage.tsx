import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { FolderTree, Gamepad2, Keyboard, RefreshCw, Settings2, ShieldCheck, SlidersHorizontal, Sun } from "lucide-react";
import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { isTauri } from "@/app/window";
import { useSelectedServer } from "@/app/useSelectedServer";
import { Button, Dialog, IconButton, Menu, MenuContent, MenuItem, MenuTrigger, PageHeader, Panel, StatusPill, toast } from "@/design";
import { listen, type Event as TauriEvent } from "@tauri-apps/api/event";
import { L911_EVENT, type CoreEvent } from "@/lib/ipc/core.gen";
import { call, fkeys } from "./api";
import { EditorArea } from "./EditorArea";
import { FileTree } from "./FileTree";
import type { FileState, VisualKind } from "./ipc.gen";
import { formatBytes, STATE_TONE } from "./model";
import { SidePanel } from "./SidePanel";
import { useFilesUi } from "./store";
import { ensureFilesStrings, useErrorText } from "./strings";
import { VisualEditor } from "./VisualEditor";

// Problem states only; "from a mod" is expected and shows in the tree.
const SHOWN_STATES: FileState[] = ["corrupt", "missing", "modified", "foreign"];

const VISUALS: { kind: VisualKind; icon: React.ReactNode }[] = [
  { kind: "gta5_settings", icon: <Gamepad2 /> },
  { kind: "visualsettings", icon: <Sun /> },
  { kind: "fivem_cfg", icon: <Keyboard /> },
  { kind: "citizenfx_ini", icon: <Settings2 /> },
];

/** Files: tree on the side, editor in the centre, backups on the edge (DESIGN.md §9). */
export function FilesPage() {
  ensureFilesStrings();
  const { t } = useTranslation();
  const qc = useQueryClient();
  const errText = useErrorText();
  const { entry } = useSelectedServer();
  const openVisual = useFilesUi((s) => s.openVisual);
  const overview = useQuery({ queryKey: fkeys.overview, queryFn: () => call("overview") });
  useLiveEvents();

  const rescan = useMutation({
    mutationFn: () => call("rescan"),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: fkeys.all });
      toast({ tone: "ok", title: t("files:header.rescanned") });
    },
    onError: (e) => toast({ tone: "danger", title: t("files:header.rescanFailed"), description: errText(e) }),
  });

  const counts = overview.data?.summary.counts;

  return (
    <div className="flex h-full flex-col">
      <PageHeader
        icon={<FolderTree />}
        title={t("nav.files")}
        description={t("files:header.description")}
        art={entry ? { seed: entry.server.key, color: entry.color, bannerUrl: entry.server.banner_url } : null}
        tools={
          <>
            {counts &&
              SHOWN_STATES.filter((s) => counts[s] > 0).map((s) => (
                <StatusPill key={s} tone={STATE_TONE[s]}>
                  {t(`files:stateCount.${s}`, { count: counts[s] })}
                </StatusPill>
              ))}
            {overview.data?.baseline.exists && (
              <StatusPill tone="ok">
                <ShieldCheck className="size-3.5" />
                {t("files:header.baseline")}
              </StatusPill>
            )}
            <Menu>
              <MenuTrigger asChild>
                <Button variant="secondary" icon={<SlidersHorizontal />} data-testid="visual-menu">
                  {t("files:header.visualEditors")}
                </Button>
              </MenuTrigger>
              <MenuContent align="end">
                {VISUALS.map((v) => (
                  <MenuItem key={v.kind} icon={v.icon} onSelect={() => openVisual(v.kind)}>
                    {t(`files:visual.kind.${v.kind}`)}
                  </MenuItem>
                ))}
              </MenuContent>
            </Menu>
            <IconButton label={t("files:header.rescan")} onClick={() => rescan.mutate()} disabled={rescan.isPending}>
              <RefreshCw className={rescan.isPending ? "opacity-40" : undefined} />
            </IconButton>
          </>
        }
      />
      <div className="flex min-h-0 flex-1 gap-3 px-6 pt-4 pb-5">
        <Panel className="flex w-[264px] shrink-0 flex-col overflow-hidden">
          <FileTree />
        </Panel>
        <Panel className="flex min-w-0 flex-1 flex-col overflow-hidden">
          <EditorArea />
        </Panel>
        <Panel className="flex w-[256px] shrink-0 flex-col overflow-hidden">
          <SidePanel />
        </Panel>
      </div>
      <VisualEditor />
      <BaselinePrompt />
    </div>
  );
}

/** First run: "Is FiveM clean right now?" — asked once (SYSTEM.md 2.2). */
function BaselinePrompt() {
  const { t, i18n } = useTranslation();
  const qc = useQueryClient();
  const errText = useErrorText();
  const overview = useQuery({ queryKey: fkeys.overview, queryFn: () => call("overview") });
  const b = overview.data?.baseline;
  const open = !!b && !b.exists && !b.asked && !overview.data?.paths_error;
  const done = () => void qc.invalidateQueries({ queryKey: fkeys.all });
  const create = useMutation({
    mutationFn: () => call("baselineCreate"),
    onSuccess: (r) => {
      toast({ tone: "ok", title: t("files:baseline.saved"), description: t("files:baseline.savedLine", { count: r.files, size: formatBytes(r.total_size, i18n.language) }) });
      done();
    },
    onError: (e) => toast({ tone: "danger", title: t("files:baseline.failed"), description: errText(e) }),
  });
  const dismiss = useMutation({ mutationFn: () => call("baselineDismiss"), onSuccess: done });
  return (
    <Dialog
      open={open}
      onOpenChange={(o) => !o && dismiss.mutate()}
      title={t("files:baseline.title")}
      description={t("files:baseline.line")}
      closeLabel={t("files:common.close")}
      footer={
        <>
          <Button variant="ghost" onClick={() => dismiss.mutate()} disabled={create.isPending}>
            {t("files:baseline.notNow")}
          </Button>
          <Button variant="primary" icon={<ShieldCheck />} onClick={() => create.mutate()} disabled={create.isPending} data-testid="baseline-yes">
            {create.isPending ? t("files:baseline.saving") : t("files:baseline.yes")}
          </Button>
        </>
      }
    >
      <p className="text-small text-text-3">{t("files:baseline.detail")}</p>
    </Dialog>
  );
}

/** Core events → fresh data (GameFileChanged from the watcher, FiveMUpdated → new baseline). */
function useLiveEvents() {
  const qc = useQueryClient();
  useEffect(() => {
    if (!isTauri()) return;
    let off: (() => void) | undefined;
    let alive = true;
    const onEvent = (e: TauriEvent<CoreEvent>) => {
      const ev = e.payload;
      if (ev.type === "GameFileChanged") {
        void qc.invalidateQueries({ queryKey: ["files", "tree"] });
        void qc.invalidateQueries({ queryKey: fkeys.watch });
        void qc.invalidateQueries({ queryKey: fkeys.overview });
        // A clean open document reloads; one with unsaved edits is caught by the hash check on save.
        const lower = ev.data.path.toLowerCase();
        if (!useFilesUi.getState().dirty[`file:${lower}`])
          void qc.invalidateQueries({ predicate: (q) => q.queryKey[1] === "doc" && String(q.queryKey[2]).toLowerCase() === lower });
      } else if (ev.type === "FiveMUpdated" || ev.type === "ModChanged" || ev.type === "GameExited") {
        void qc.invalidateQueries({ queryKey: fkeys.all });
      }
    };
    void listen(L911_EVENT, onEvent).then((u) => (alive ? (off = u) : u()));
    return () => {
      alive = false;
      off?.();
    };
  }, [qc]);
}
