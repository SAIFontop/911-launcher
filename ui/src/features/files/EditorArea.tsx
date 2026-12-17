import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Archive, ChevronRight, CircleX, FileCode, FileWarning, FolderTree, Lock, RotateCcw, Save, SlidersHorizontal, TriangleAlert, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button, cn, Dialog, EmptyState, IconButton, Skeleton, StatusPill, Tag, toast, Tooltip } from "@/design";
import { call, errorCode, fkeys } from "./api";
import { CodeEditor, disposeModel } from "./CodeEditor";
import { DiffView } from "./DiffView";
import type { Issue, TextDoc, VisualKind } from "./ipc.gen";
import { baseName, formatBytes, formatTime, STATE_TONE, visualKindOf } from "./model";
import { RpfBrowser } from "./RpfBrowser";
import { useFilesUi, type Tab } from "./store";
import { useErrorText } from "./strings";

/* ------------------------------------------------------------------ tabs */

export function EditorArea() {
  const { t } = useTranslation();
  const tabs = useFilesUi((s) => s.tabs);
  const active = useFilesUi((s) => s.active);
  const diff = useFilesUi((s) => s.diff);
  const tab = tabs.find((x) => x.id === active) ?? null;

  return (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col">
      {tabs.length > 0 && <TabBar />}
      {!tab && (
        <div className="flex flex-1 items-center justify-center">
          <EmptyState icon={<FolderTree />} title={t("files:editor.emptyTitle")} line={t("files:editor.emptyLine")} />
        </div>
      )}
      {tab && diff && tab.type === "file" && diff.path.toLowerCase() === tab.path.toLowerCase() ? (
        <DiffPane key={diff.backupId} backupId={diff.backupId} path={diff.path} />
      ) : tab?.type === "rpf" ? (
        <RpfBrowser key={tab.id} path={tab.path} />
      ) : tab ? (
        <DocView key={tab.id} tab={tab} />
      ) : null}
    </div>
  );
}

function TabBar() {
  const { t } = useTranslation();
  const { tabs, active, dirty, activate, close } = useFilesUi();
  return (
    <div role="tablist" aria-label={t("files:editor.tabs")} className="no-scrollbar flex h-10 shrink-0 items-stretch overflow-x-auto border-b border-line">
      {tabs.map((x) => {
        const on = x.id === active;
        const name = x.type === "entry" ? baseName(x.entry) : baseName(x.path);
        return (
          <div
            key={x.id}
            role="tab"
            aria-selected={on}
            title={x.type === "entry" ? `${x.path} › ${x.entry}` : x.path}
            onClick={() => activate(x.id)}
            onAuxClick={(e) => e.button === 1 && closeTab(x, close)}
            className={cn(
              "group relative flex max-w-56 shrink-0 cursor-pointer items-center gap-2 border-e border-line ps-3 pe-1.5 text-small",
              "transition-colors duration-(--dur-fast) ease-launch",
              on ? "bg-hover text-text after:absolute after:inset-x-0 after:top-0 after:h-0.5 after:bg-accent after:shadow-[0_0_12px_var(--color-accent-glow)]" : "text-text-2 hover:text-text",
            )}
          >
            <span className="inline-flex text-text-3 [&_svg]:size-3.5">{x.type === "rpf" ? <Archive /> : x.type === "entry" ? <Lock /> : <FileCode />}</span>
            <span className="truncate">{name}</span>
            <button
              type="button"
              aria-label={t("files:editor.closeTab")}
              onClick={(e) => {
                e.stopPropagation();
                closeTab(x, close);
              }}
              className="relative inline-flex size-6 shrink-0 cursor-pointer items-center justify-center rounded-sm text-text-3 hover:bg-press hover:text-text [&_svg]:size-3.5"
            >
              {dirty[x.id] ? <span className="size-2 rounded-full bg-text-2 group-hover:hidden" /> : null}
              <X className={cn(dirty[x.id] && "hidden group-hover:block")} />
            </button>
          </div>
        );
      })}
    </div>
  );
}

function closeTab(tab: Tab, close: (id: string) => void) {
  // Unsaved edits are dropped on close; the file on disk is untouched.
  disposeModel(tab.id);
  close(tab.id);
}

/* ------------------------------------------------------------------ document */

function DocView({ tab }: { tab: Exclude<Tab, { type: "rpf" }> }) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const errText = useErrorText();
  const setDirty = useFilesUi((s) => s.setDirty);
  const dirty = useFilesUi((s) => !!s.dirty[tab.id]);
  const reveal = useFilesUi((s) => (s.reveal?.id === tab.id ? s.reveal : null));
  const openVisual = useFilesUi((s) => s.openVisual);
  const key = tab.type === "file" ? fkeys.doc(tab.path) : fkeys.rpfEntry(tab.path, tab.entry);
  const doc = useQuery({
    queryKey: key,
    queryFn: () => (tab.type === "file" ? call("read", tab.path) : call("rpfReadText", tab.path, tab.entry)),
    retry: false,
  });
  const [issues, setIssues] = useState<Issue[] | null>(null);
  const [problemsOpen, setProblemsOpen] = useState(false);
  const [confirm, setConfirm] = useState<null | "invalid" | "conflict">(null);
  const buffer = useRef<string | null>(null);
  const validateTimer = useRef<number | undefined>(undefined);

  const d = doc.data;
  const shown = issues ?? d?.report.issues ?? [];
  const errors = shown.filter((i) => i.severity === "error").length;
  const warnings = shown.filter((i) => i.severity === "warning").length;
  const visual: VisualKind | null = tab.type === "file" ? visualKindOf(tab.path) : null;
  const writable = !!d?.writable && tab.type === "file";

  useEffect(() => {
    setIssues(null);
  }, [d?.hash]);

  useEffect(() => () => window.clearTimeout(validateTimer.current), []);

  const onChange = useCallback(
    (text: string, isDirty: boolean) => {
      buffer.current = text;
      setDirty(tab.id, isDirty);
      if (tab.type !== "file") return;
      window.clearTimeout(validateTimer.current);
      validateTimer.current = window.setTimeout(() => {
        call("validate", tab.path, text).then((r) => setIssues(r.issues), () => {});
      }, 320);
    },
    [setDirty, tab],
  );

  const save = useMutation({
    mutationFn: ({ force, overwrite }: { force: boolean; overwrite?: boolean }) => {
      if (tab.type !== "file" || !d) throw new Error("not a file");
      return call("write", tab.path, buffer.current ?? d.text, force, overwrite ? null : d.hash);
    },
    onSuccess: (r) => {
      setConfirm(null);
      setDirty(tab.id, false);
      if (r.backup_id) toast({ tone: "ok", title: t("files:save.saved"), description: t("files:save.backedUp") });
      else toast({ tone: "info", title: t("files:save.unchanged") });
      void qc.invalidateQueries({ queryKey: key });
      void qc.invalidateQueries({ queryKey: ["files", "backups"] });
      void qc.invalidateQueries({ queryKey: ["files", "tree"] });
      void qc.invalidateQueries({ queryKey: fkeys.overview });
    },
    onError: (e) => {
      const code = errorCode(e);
      if (code === "files.invalid") return setConfirm("invalid");
      if (code === "files.conflict") return setConfirm("conflict");
      toast({ tone: "danger", title: t("files:save.failed"), description: errText(e) });
    },
  });

  const doSave = useCallback(() => {
    if (!writable || save.isPending) return;
    if (!useFilesUi.getState().dirty[tab.id]) return;
    if (errors > 0) return setConfirm("invalid");
    save.mutate({ force: false });
  }, [writable, save, tab.id, errors]);

  if (doc.isLoading) return <DocSkeleton />;
  if (doc.isError || !d) return <DocError tab={tab} error={doc.error} />;

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {/* toolbar */}
      <div className="flex h-12 shrink-0 items-center gap-3 border-b border-line px-4">
        <Breadcrumb tab={tab} />
        {d.status?.state && d.status.state !== "original" && (
          <StatusPill tone={STATE_TONE[d.status.state]}>{t(`files:state.${d.status.state}`)}</StatusPill>
        )}
        {!writable && (
          <Tag icon={<Lock />} className="h-6">
            {t("files:editor.readOnly")}
          </Tag>
        )}
        <div className="flex-1" />
        <button
          type="button"
          onClick={() => setProblemsOpen((o) => !o)}
          className="inline-flex h-7 cursor-pointer items-center gap-2.5 rounded-sm px-2 text-small hover:bg-hover"
          aria-label={t("files:problems.toggle")}
          data-testid="problems-toggle"
        >
          <span className={cn("inline-flex items-center gap-1 [&_svg]:size-3.5", errors ? "text-danger" : "text-text-3")}>
            <CircleX />
            <span className="font-mono tnum">{errors}</span>
          </span>
          <span className={cn("inline-flex items-center gap-1 [&_svg]:size-3.5", warnings ? "text-warn" : "text-text-3")}>
            <TriangleAlert />
            <span className="font-mono tnum">{warnings}</span>
          </span>
        </button>
        {visual && (
          <Button variant="secondary" size="sm" icon={<SlidersHorizontal />} onClick={() => openVisual(visual)}>
            {t("files:editor.visual")}
          </Button>
        )}
        {tab.type === "file" && (
          <Tooltip content={t("files:save.hint")} shortcut="Ctrl S">
            <Button variant="primary" size="sm" icon={<Save />} disabled={!writable || !dirty || save.isPending} onClick={doSave} data-testid="save">
              {save.isPending ? t("files:save.saving") : t("files:save.save")}
            </Button>
          </Tooltip>
        )}
      </div>

      <CodeEditor id={tab.id} text={d.text} language={d.language} readOnly={!writable} issues={shown} onChange={onChange} onSave={doSave} reveal={reveal} />

      {problemsOpen && shown.length > 0 && <Problems tabId={tab.id} issues={shown} onClose={() => setProblemsOpen(false)} />}
      {!problemsOpen && errors > 0 && <ErrorStrip issue={shown.find((i) => i.severity === "error")!} tabId={tab.id} onMore={() => setProblemsOpen(true)} />}

      <DocFooter doc={d} />

      <Dialog
        open={confirm === "invalid"}
        onOpenChange={(o) => !o && setConfirm(null)}
        title={t("files:save.invalidTitle", { count: errors })}
        description={t("files:save.invalidLine")}
        closeLabel={t("files:common.close")}
        footer={
          <>
            <Button variant="ghost" onClick={() => setConfirm(null)}>
              {t("files:save.fixFirst")}
            </Button>
            <Button variant="danger" onClick={() => save.mutate({ force: true })}>
              {t("files:save.saveAnyway")}
            </Button>
          </>
        }
      />
      <Dialog
        open={confirm === "conflict"}
        onOpenChange={(o) => !o && setConfirm(null)}
        title={t("files:save.conflictTitle")}
        description={t("files:save.conflictLine")}
        closeLabel={t("files:common.close")}
        footer={
          <>
            <Button
              variant="ghost"
              onClick={() => {
                setConfirm(null);
                disposeModel(tab.id);
                setDirty(tab.id, false);
                void qc.invalidateQueries({ queryKey: key });
              }}
            >
              {t("files:save.reload")}
            </Button>
            <Button variant="danger" onClick={() => save.mutate({ force: errors > 0, overwrite: true })}>
              {t("files:save.overwrite")}
            </Button>
          </>
        }
      />
    </div>
  );
}

function Breadcrumb({ tab }: { tab: Exclude<Tab, { type: "rpf" }> }) {
  const parts = tab.path.split("\\").filter(Boolean);
  const tail = tab.type === "entry" ? [...parts.slice(-1), ...tab.entry.split("/")] : parts.slice(-3);
  return (
    <div className="flex min-w-0 items-center gap-1 font-mono text-small text-text-3" title={tab.type === "entry" ? `${tab.path} › ${tab.entry}` : tab.path}>
      {tail.map((p, i) => (
        <span key={i} className="flex min-w-0 items-center gap-1">
          {i > 0 && <ChevronRight className="size-3 shrink-0 rtl:rotate-180" />}
          <span className={cn("truncate", i === tail.length - 1 && "text-text")}>{p}</span>
        </span>
      ))}
    </div>
  );
}

function ErrorStrip({ issue, tabId, onMore }: { issue: Issue; tabId: string; onMore(): void }) {
  const { t } = useTranslation();
  const revealAt = useFilesUi((s) => s.revealAt);
  return (
    <div className="flex h-9 shrink-0 items-center gap-3 border-t border-danger/30 bg-danger/8 px-4 text-small" data-testid="error-strip">
      <CircleX className="size-4 shrink-0 text-danger" />
      <button type="button" className="min-w-0 flex-1 cursor-pointer truncate text-start text-text" onClick={() => revealAt(tabId, issue.line, issue.column)}>
        <span className="me-2 font-mono text-danger tnum">{t("files:problems.at", { line: issue.line, column: issue.column })}</span>
        {issue.message}
      </button>
      <Button variant="ghost" size="sm" onClick={onMore}>
        {t("files:problems.all")}
      </Button>
    </div>
  );
}

function Problems({ tabId, issues, onClose }: { tabId: string; issues: Issue[]; onClose(): void }) {
  const { t } = useTranslation();
  const revealAt = useFilesUi((s) => s.revealAt);
  return (
    <div className="flex max-h-36 shrink-0 flex-col border-t border-line">
      <div className="flex h-8 items-center gap-2 px-4">
        <span className="text-micro font-semibold tracking-[0.06em] text-text-2 uppercase">{t("files:problems.title")}</span>
        <span className="font-mono text-micro text-text-3">{issues.length}</span>
        <div className="flex-1" />
        <IconButton label={t("files:common.close")} onClick={onClose} className="size-7" noTooltip>
          <X />
        </IconButton>
      </div>
      <div className="min-h-0 overflow-y-auto pb-1">
        {issues.map((i, n) => (
          <button
            key={n}
            type="button"
            onClick={() => revealAt(tabId, i.line, i.column)}
            className="flex h-7 w-full cursor-pointer items-center gap-2.5 px-4 text-start text-small hover:bg-hover"
          >
            {i.severity === "error" ? (
              <CircleX className="size-3.5 shrink-0 text-danger" />
            ) : i.severity === "warning" ? (
              <TriangleAlert className="size-3.5 shrink-0 text-warn" />
            ) : (
              <FileWarning className="size-3.5 shrink-0 text-siren-blue" />
            )}
            <span className="min-w-0 flex-1 truncate text-text-2">{i.message}</span>
            <span className="font-mono text-micro text-text-3">{i.code}</span>
            <span className="w-16 text-end font-mono text-micro text-text-3 tnum">{t("files:problems.at", { line: i.line, column: i.column })}</span>
          </button>
        ))}
      </div>
    </div>
  );
}

function DocFooter({ doc }: { doc: TextDoc }) {
  const { t, i18n } = useTranslation();
  return (
    <div className="flex h-7 shrink-0 items-center gap-4 border-t border-line px-4 font-mono text-micro text-text-3">
      <span>{t(`files:encoding.${doc.encoding}`)}</span>
      <span>{doc.eol === "none" ? "—" : doc.eol.toUpperCase()}</span>
      <span>{doc.language}</span>
      <span className="tnum">{formatBytes(doc.size, i18n.language)}</span>
      <div className="flex-1" />
      <Tooltip content={t("files:editor.hash")}>
        <span className="tnum">{doc.hash.slice(0, 12)}</span>
      </Tooltip>
    </div>
  );
}

function DocSkeleton() {
  return (
    <div className="flex flex-1 flex-col gap-3 p-5">
      <Skeleton className="h-6 w-72" />
      {[80, 62, 90, 45, 70, 55].map((w, i) => (
        <div key={i} style={{ width: `${w}%` }}>
          <Skeleton className="h-3.5" rounded="sm" />
        </div>
      ))}
    </div>
  );
}

function DocError({ tab, error }: { tab: Exclude<Tab, { type: "rpf" }>; error: unknown }) {
  const { t, i18n } = useTranslation();
  const errText = useErrorText();
  const code = errorCode(error);
  const status = useQuery({ queryKey: ["files", "status", tab.path], queryFn: () => call("status", tab.path), enabled: tab.type === "file" });
  const s = status.data;
  return (
    <div className="flex flex-1 items-center justify-center">
      <EmptyState
        icon={code === "files.binary" ? <Archive /> : <FileWarning />}
        title={code === "files.binary" ? t("files:editor.binaryTitle") : code === "files.not_found" ? t("files:editor.missingTitle") : t("files:editor.openFailed")}
        line={
          code === "files.binary"
            ? t("files:editor.binaryLine", { size: formatBytes(s?.size, i18n.language) })
            : code === "files.not_found"
              ? t("files:editor.missingLine")
              : errText(error)
        }
        action={s?.state ? <StatusPill tone={STATE_TONE[s.state]}>{t(`files:state.${s.state}`)}</StatusPill> : undefined}
      />
    </div>
  );
}

/* ------------------------------------------------------------------ diff */

function DiffPane({ backupId, path }: { backupId: string; path: string }) {
  const { t, i18n } = useTranslation();
  const qc = useQueryClient();
  const errText = useErrorText();
  const showDiff = useFilesUi((s) => s.showDiff);
  const [confirm, setConfirm] = useState(false);
  const diff = useQuery({ queryKey: fkeys.diff(backupId, path), queryFn: () => call("diff", backupId, path) });
  const restore = useMutation({
    mutationFn: () => call("restore", backupId, [path]),
    onSuccess: () => {
      setConfirm(false);
      showDiff(null);
      toast({ tone: "ok", title: t("files:restore.done"), description: t("files:restore.undoable") });
      void qc.invalidateQueries({ queryKey: ["files"] });
    },
    onError: (e) => toast({ tone: "danger", title: t("files:restore.failed"), description: errText(e) }),
  });
  const d = diff.data;
  return (
    <div className="flex min-h-0 flex-1 flex-col" data-testid="diff-pane">
      <div className="flex h-12 shrink-0 items-center gap-3 border-b border-line px-4">
        <span className="inline-flex text-siren-blue [&_svg]:size-4">
          <RotateCcw />
        </span>
        <div className="flex min-w-0 flex-col">
          <span className="truncate text-small font-semibold text-text">{d ? t("files:diff.title", { when: formatTime(d.backup_created_at, i18n.language) }) : "…"}</span>
          <span className="truncate text-micro text-text-3">{d?.backup_reason}</span>
        </div>
        <div className="flex-1" />
        <div className="hidden items-center gap-6 text-micro font-semibold tracking-[0.06em] text-text-3 uppercase lg:flex">
          <span>{t("files:diff.before")}</span>
          <span className="text-text-3">→</span>
          <span>{t("files:diff.after")}</span>
        </div>
        <Button variant="secondary" size="sm" icon={<RotateCcw />} disabled={!d || d.before == null} onClick={() => setConfirm(true)}>
          {t("files:restore.action")}
        </Button>
        <IconButton label={t("files:diff.close")} onClick={() => showDiff(null)}>
          <X />
        </IconButton>
      </div>
      {diff.isLoading && <DocSkeleton />}
      {diff.isError && (
        <div className="flex flex-1 items-center justify-center">
          <EmptyState icon={<FileWarning />} title={t("files:diff.failed")} line={errText(diff.error)} />
        </div>
      )}
      {d && d.binary && (
        <div className="flex flex-1 items-center justify-center">
          <EmptyState icon={<Archive />} title={t("files:diff.binary")} />
        </div>
      )}
      {d && !d.binary && <DiffView before={d.before ?? ""} after={d.after ?? ""} language={d.language} />}
      <Dialog
        open={confirm}
        onOpenChange={setConfirm}
        title={t("files:restore.confirmTitle")}
        description={t("files:restore.confirmLine", { name: baseName(path) })}
        closeLabel={t("files:common.close")}
        footer={
          <>
            <Button variant="ghost" onClick={() => setConfirm(false)}>
              {t("files:common.cancel")}
            </Button>
            <Button variant="primary" icon={<RotateCcw />} disabled={restore.isPending} onClick={() => restore.mutate()}>
              {t("files:restore.action")}
            </Button>
          </>
        }
      />
    </div>
  );
}
