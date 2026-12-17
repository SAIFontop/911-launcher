import { useMutation, useQuery } from "@tanstack/react-query";
import { Archive, Box, Download, FileCode, FileText, Folder, Lock, Search } from "lucide-react";
import { useMemo, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Button, cn, EmptyState, IconButton, Input, Skeleton, Tag, toast } from "@/design";
import { call, fkeys } from "./api";
import type { RpfEntry } from "./ipc.gen";
import { baseName, formatBytes, isTexty, kindOf } from "./model";
import { entryTab, useFilesUi } from "./store";
import { useErrorText } from "./strings";
import { useGtaformatsUnavailable } from "@/lib/build";

const ROW = 32;

function entryIcon(e: RpfEntry): ReactNode {
  if (e.kind === "dir") return <Folder className="text-siren-blue/80" />;
  if (e.kind === "archive") return <Archive className="text-warn" />;
  if (e.kind === "resource") return <Box className="text-text-3" />;
  const k = kindOf(e.path);
  return k === "xml" || k === "meta" ? <FileCode className="text-text-2" /> : <FileText className="text-text-2" />;
}

/** Read-only browser of an RPF archive (through the gtaformats sidecar). */
export function RpfBrowser({ path }: { path: string }) {
  const { t, i18n } = useTranslation();
  const errText = useErrorText();
  const open = useFilesUi((s) => s.open);
  const [filter, setFilter] = useState("");
  const [top, setTop] = useState(0);
  const [height, setHeight] = useState(480);
  const scroller = useRef<HTMLDivElement>(null);
  // Distributable build (no CodeWalker) or gtaformats removed: say so instead of a raw sidecar error.
  const unavailable = useGtaformatsUnavailable();
  const list = useQuery({ queryKey: fkeys.rpf(path), queryFn: () => call("rpfList", path), retry: false, staleTime: 5 * 60_000, enabled: !unavailable });

  const rows = useMemo(() => {
    const all = (list.data?.entries ?? []).filter((e) => e.kind !== "dir");
    const f = filter.trim().toLowerCase();
    return f ? all.filter((e) => e.path.toLowerCase().includes(f)) : all;
  }, [list.data, filter]);

  const extract = useMutation({
    mutationFn: (entry: string) => call("rpfExtract", path, entry),
    onSuccess: (r) => toast({ tone: "ok", title: t("files:rpf.extracted"), description: r.out }),
    onError: (e) => toast({ tone: "danger", title: t("files:rpf.extractFailed"), description: errText(e) }),
  });

  const first = Math.max(0, Math.floor(top / ROW) - 8);
  const last = Math.min(rows.length, Math.ceil((top + height) / ROW) + 8);
  const d = list.data;

  if (unavailable) {
    return (
      <div className="flex min-h-0 flex-1 items-center justify-center" data-testid="rpf-unavailable">
        <EmptyState icon={<Archive />} title={t(`files:rpf.unavailable.${unavailable}.title`)} line={t(`files:rpf.unavailable.${unavailable}.line`)} />
      </div>
    );
  }

  return (
    <div className="flex min-h-0 flex-1 flex-col" data-testid="rpf-browser">
      <div className="flex h-12 shrink-0 items-center gap-3 border-b border-line px-4">
        <span className="inline-flex text-warn [&_svg]:size-4">
          <Archive />
        </span>
        <span className="min-w-0 truncate font-mono text-small text-text" title={path}>
          {baseName(path)}
        </span>
        {d && (
          <>
            <Tag className="h-6" mono>
              {d.encryption.toUpperCase()}
            </Tag>
            <span className="text-small text-text-3">{t("files:rpf.entries", { count: d.entry_count })}</span>
          </>
        )}
        <Tag icon={<Lock />} className="h-6">
          {t("files:editor.readOnly")}
        </Tag>
        <div className="flex-1" />
        <Input
          icon={<Search />}
          value={filter}
          onChange={(e) => {
            setFilter(e.target.value);
            scroller.current?.scrollTo({ top: 0 });
          }}
          placeholder={t("files:rpf.filter")}
          aria-label={t("files:rpf.filter")}
          className="h-8 w-64 text-small"
        />
      </div>
      <div className="grid h-8 shrink-0 grid-cols-[1fr_96px_96px_72px] items-center gap-3 border-b border-line px-4 text-micro font-semibold tracking-[0.06em] text-text-3 uppercase">
        <span>{t("files:rpf.col.path")}</span>
        <span className="text-end">{t("files:rpf.col.size")}</span>
        <span className="text-end">{t("files:rpf.col.stored")}</span>
        <span />
      </div>
      {list.isLoading && (
        <div className="flex flex-col gap-2 p-4">
          {Array.from({ length: 9 }, (_, i) => (
            <Skeleton key={i} className="h-5" rounded="sm" />
          ))}
        </div>
      )}
      {list.isError && (
        <div className="flex flex-1 items-center justify-center">
          <EmptyState icon={<Archive />} title={t("files:rpf.failed")} line={errText(list.error)} />
        </div>
      )}
      {d && (
        <div
          ref={(el) => {
            scroller.current = el;
            if (el && el.clientHeight && el.clientHeight !== height) setHeight(el.clientHeight);
          }}
          onScroll={(e) => setTop(e.currentTarget.scrollTop)}
          className="relative min-h-0 flex-1 overflow-y-auto"
        >
          <div style={{ height: rows.length * ROW }} className="relative">
            {rows.slice(first, last).map((e, i) => {
              const texty = e.kind === "file" && isTexty(kindOf(e.path));
              return (
                <div
                  key={e.path}
                  style={{ top: (first + i) * ROW, height: ROW }}
                  onDoubleClick={() => texty && open(entryTab(path, e.path))}
                  className={cn(
                    "group absolute inset-x-0 grid grid-cols-[1fr_96px_96px_72px] items-center gap-3 px-4 text-small",
                    "transition-colors duration-(--dur-fast) hover:bg-hover",
                  )}
                >
                  <button
                    type="button"
                    disabled={!texty}
                    onClick={() => texty && open(entryTab(path, e.path))}
                    className="flex min-w-0 items-center gap-2 text-start enabled:cursor-pointer [&_svg]:size-4 [&_svg]:shrink-0 [&_svg]:stroke-[1.75]"
                  >
                    {entryIcon(e)}
                    <span className="flex min-w-0 font-mono">
                      <span className="truncate text-text-3">{e.path.includes("/") ? e.path.slice(0, e.path.lastIndexOf("/") + 1) : ""}</span>
                      <span className={cn("shrink-0", texty ? "text-text" : "text-text-2")}>{baseName(e.path)}</span>
                    </span>
                  </button>
                  <span className="text-end font-mono text-micro text-text-2 tnum">{formatBytes(e.size, i18n.language)}</span>
                  <span className="text-end font-mono text-micro text-text-3 tnum">{e.stored_size ? formatBytes(e.stored_size, i18n.language) : "—"}</span>
                  <span className="flex justify-end opacity-0 transition-opacity group-hover:opacity-100">
                    <IconButton label={t("files:rpf.extract")} className="size-7" onClick={() => extract.mutate(e.path)}>
                      <Download />
                    </IconButton>
                  </span>
                </div>
              );
            })}
          </div>
          {rows.length === 0 && (
            <div className="flex justify-center py-10">
              <Button variant="ghost" onClick={() => setFilter("")}>
                {t("files:rpf.clearFilter")}
              </Button>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
