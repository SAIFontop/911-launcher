import { useQuery } from "@tanstack/react-query";
import { Activity, Archive, Cpu, FilePen, FilePlus, FileX, RotateCcw } from "lucide-react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { cn, EmptyState, Skeleton, Tabs, Tooltip } from "@/design";
import { call, fkeys } from "./api";
import type { FileChangeKind } from "./ipc.gen";
import { baseName, formatBytes, formatTime, relativeTime, STATE_TONE } from "./model";
import { fileTab, useFilesUi } from "./store";

/** The edge panel: backups timeline of the open file (or all), and live file activity. */
export function SidePanel() {
  const { t } = useTranslation();
  const side = useFilesUi((s) => s.side);
  const setSide = useFilesUi((s) => s.setSide);
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <Tabs
        value={side}
        onValueChange={(v) => setSide(v as "backups" | "activity")}
        items={[
          { value: "backups", label: t("files:side.backups"), icon: <RotateCcw /> },
          { value: "activity", label: t("files:side.activity"), icon: <Activity /> },
        ]}
        className="px-2"
      />
      {side === "backups" ? <Backups /> : <ActivityList />}
    </div>
  );
}

const SOURCE_TONE: Record<string, string> = { files: "text-siren-blue", mods: "text-accent", repair: "text-ok" };

function Backups() {
  const { t, i18n } = useTranslation();
  const tab = useFilesUi((s) => s.tabs.find((x) => x.id === s.active));
  const diff = useFilesUi((s) => s.diff);
  const showDiff = useFilesUi((s) => s.showDiff);
  const path = tab?.type === "file" ? tab.path : null;
  const list = useQuery({ queryKey: fkeys.backups(path), queryFn: () => call("backups", path) });

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="truncate px-4 pt-3 pb-2 text-small text-text-3" title={path ?? undefined}>
        {path ? t("files:side.forFile", { name: baseName(path) }) : t("files:side.allBackups")}
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto px-2 pb-3">
        {list.isLoading && [0, 1, 2].map((i) => <Skeleton key={i} className="mx-2 mb-3 h-14" />)}
        {list.data?.length === 0 && <EmptyState icon={<RotateCcw />} title={t("files:side.noBackups")} line={t("files:side.noBackupsLine")} className="px-2 py-8" />}
        <ol className="relative">
          {list.data?.map((b, i) => {
            const on = diff?.backupId === b.id;
            const canDiff = !!path;
            return (
              <li key={b.id} className="relative">
                {/* rail */}
                <span aria-hidden className={cn("absolute start-[19px] top-0 w-px bg-line-strong", i === 0 ? "top-5" : "", "bottom-0", i === (list.data?.length ?? 0) - 1 && "h-5")} />
                <button
                  type="button"
                  disabled={!canDiff}
                  onClick={() => path && showDiff(on ? null : { backupId: b.id, path })}
                  data-testid="backup-item"
                  className={cn(
                    "relative flex w-full gap-3 rounded-md py-2.5 ps-3 pe-2 text-start transition-colors duration-(--dur-fast) ease-launch",
                    canDiff ? "cursor-pointer hover:bg-hover" : "cursor-default",
                    on && "bg-press",
                  )}
                >
                  <span
                    className={cn(
                      "relative z-10 mt-1 size-3.5 shrink-0 rounded-full border-2 bg-bg",
                      on ? "border-accent shadow-[0_0_10px_var(--color-accent-glow)]" : i === 0 ? "border-siren-blue" : "border-line-strong",
                    )}
                  />
                  <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                    <span className="flex items-baseline gap-2">
                      <Tooltip content={formatTime(b.created_at, i18n.language)}>
                        <span className="text-small font-semibold text-text">{relativeTime(b.created_at, i18n.language)}</span>
                      </Tooltip>
                      <span className={cn("text-micro font-semibold tracking-[0.06em] uppercase", SOURCE_TONE[b.source] ?? "text-text-3")}>{t(`files:source.${b.source}`, b.source)}</span>
                    </span>
                    <span className="truncate text-small text-text-2">{b.reason}</span>
                    <span className="font-mono text-micro text-text-3 tnum">
                      {t("files:side.filesCount", { count: b.files })} · {formatBytes(b.total_size, i18n.language)}
                      {b.pinned_by.length > 0 && ` · ${t("files:side.pinned")}`}
                    </span>
                  </span>
                </button>
              </li>
            );
          })}
        </ol>
      </div>
    </div>
  );
}

const KIND_ICON: Record<FileChangeKind, ReactNode> = {
  created: <FilePlus />,
  modified: <FilePen />,
  removed: <FileX />,
  renamed: <Archive />,
};

const TONE_TEXT = { ok: "text-ok", warn: "text-warn", danger: "text-danger", blue: "text-siren-blue", accent: "text-accent", neutral: "text-text-3" } as const;

function ActivityList() {
  const { t, i18n } = useTranslation();
  const open = useFilesUi((s) => s.open);
  const page = useQuery({ queryKey: fkeys.watch, queryFn: () => call("watchEvents", 0), refetchInterval: 5000 });
  const events = [...(page.data?.events ?? [])].sort((a, b) => b.seq - a.seq);
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex items-center gap-2 px-4 pt-3 pb-2 text-small text-text-3">
        <span className={cn("size-2 rounded-full", page.data?.watching ? "animate-live-pulse bg-ok" : "bg-text-3")} />
        {page.data?.watching ? t("files:side.watching") : t("files:side.notWatching")}
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto px-2 pb-3">
        {events.length === 0 && !page.isLoading && <EmptyState icon={<Activity />} title={t("files:side.noActivity")} className="px-2 py-8" />}
        {events.map((e) => (
          <button
            key={e.seq}
            type="button"
            title={e.path}
            onClick={() => open(fileTab(e.path))}
            className="flex w-full cursor-pointer gap-3 rounded-md px-3 py-2 text-start hover:bg-hover"
          >
            <span className={cn("mt-0.5 inline-flex [&_svg]:size-4 [&_svg]:stroke-[1.75]", e.state ? TONE_TEXT[STATE_TONE[e.state]] : "text-text-3")}>{KIND_ICON[e.kind]}</span>
            <span className="flex min-w-0 flex-1 flex-col gap-0.5">
              <span className="truncate text-small text-text">{baseName(e.path)}</span>
              <span className="flex items-center gap-1.5 truncate text-micro text-text-3">
                <Cpu className="size-3 shrink-0" />
                <span className="truncate">{e.by_process ?? t("files:side.unknownProcess")}</span>
                <span>·</span>
                <span className="shrink-0">{relativeTime(e.at, i18n.language)}</span>
              </span>
            </span>
          </button>
        ))}
      </div>
    </div>
  );
}
