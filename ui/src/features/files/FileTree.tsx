import { useQuery } from "@tanstack/react-query";
import { Archive, ChevronRight, File, FileCode, FileText, Folder, FolderOpen, Gamepad2, Lock, Search, Settings2 } from "lucide-react";
import { useMemo, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { cn, Input, Skeleton, Tooltip } from "@/design";
import { call, fkeys } from "./api";
import type { FileKind, RootKind, TreeNode } from "./ipc.gen";
import { STATE_TONE } from "./model";
import { fileTab, rpfTab, useFilesUi } from "./store";

const MAX_CHILDREN = 400;
const INDENT = 14;

const ROOT_ICON: Record<RootKind, ReactNode> = {
  fivem_app: <FolderOpen />,
  citizenfx: <Settings2 />,
  gta: <Gamepad2 />,
  gta_cl2: <Gamepad2 />,
};

function fileIcon(kind: FileKind | null | undefined): ReactNode {
  switch (kind) {
    case "xml":
    case "meta":
    case "json":
    case "lua":
    case "js":
      return <FileCode />;
    case "ini":
    case "cfg":
    case "visual_settings":
    case "text":
      return <FileText />;
    case "rpf":
      return <Archive />;
    default:
      return <File />;
  }
}

const TONE_TEXT = { ok: "text-ok", warn: "text-warn", danger: "text-danger", blue: "text-siren-blue", accent: "text-accent", neutral: "text-text-3" } as const;

export function FileTree() {
  const { t } = useTranslation();
  const [filter, setFilter] = useState("");
  const roots = useQuery({ queryKey: fkeys.tree(null), queryFn: () => call("tree", null) });

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="px-3 pt-3 pb-2">
        <Input
          icon={<Search />}
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
          placeholder={t("files:tree.filter")}
          aria-label={t("files:tree.filter")}
          className="h-8 text-small"
        />
      </div>
      <div role="tree" aria-label={t("files:tree.label")} className="min-h-0 flex-1 overflow-y-auto px-1.5 pb-3">
        {roots.isLoading &&
          [60, 48, 70, 40].map((w, i) => (
            <div key={i} className="px-2 py-1.5" style={{ width: `${w}%` }}>
              <Skeleton className="h-4" rounded="sm" />
            </div>
          ))}
        {roots.data?.map((r) => (
          <DirNode key={r.path} node={r} depth={0} filter={filter.trim().toLowerCase()} />
        ))}
      </div>
    </div>
  );
}

function DirNode({ node, depth, filter }: { node: TreeNode; depth: number; filter: string }) {
  const k = node.path.toLowerCase();
  const open = useFilesUi((s) => s.expanded[k] ?? false);
  const toggle = useFilesUi((s) => s.toggle);
  const kids = useQuery({ queryKey: fkeys.tree(node.path), queryFn: () => call("tree", node.path), enabled: open && !node.ghost });
  const shown = useMemo(() => {
    const list = kids.data ?? [];
    return filter ? list.filter((c) => c.is_dir || c.name.toLowerCase().includes(filter)) : list;
  }, [kids.data, filter]);

  return (
    <div role="group">
      <Row node={node} depth={depth} open={open} onActivate={() => toggle(node.path)} />
      {open && (
        <div>
          {kids.isLoading && (
            <div className="py-1.5" style={{ paddingInlineStart: (depth + 1) * INDENT + 28 }}>
              <Skeleton className="h-3.5 w-24" rounded="sm" />
            </div>
          )}
          {shown.slice(0, MAX_CHILDREN).map((c) => child(c, depth + 1, filter))}
          {MAX_CHILDREN < shown.length && <MoreRow depth={depth + 1} n={shown.length - MAX_CHILDREN} />}
        </div>
      )}
    </div>
  );
}

function child(c: TreeNode, depth: number, filter: string) {
  if (c.is_dir) return <DirNode key={c.path} node={c} depth={depth} filter={filter} />;
  return <FileNode key={c.path} node={c} depth={depth} />;
}

function MoreRow({ depth, n }: { depth: number; n: number }) {
  const { t } = useTranslation();
  return (
    <div className="h-7 text-small leading-7 text-text-3" style={{ paddingInlineStart: depth * INDENT + 28 }}>
      {t("files:tree.more", { count: n })}
    </div>
  );
}

function FileNode({ node, depth }: { node: TreeNode; depth: number }) {
  const open = useFilesUi((s) => s.open);
  return <Row node={node} depth={depth} onActivate={() => open(node.kind === "rpf" ? rpfTab(node.path) : fileTab(node.path))} />;
}

function Row({ node, depth, open, onActivate }: { node: TreeNode; depth: number; open?: boolean; onActivate(): void }) {
  const { t } = useTranslation();
  const selected = useFilesUi((s) => s.selected?.toLowerCase() === node.path.toLowerCase());
  const activeTab = useFilesUi((s) => s.tabs.find((x) => x.id === s.active));
  const select = useFilesUi((s) => s.select);
  const isActive = !node.is_dir && activeTab?.path.toLowerCase() === node.path.toLowerCase();
  const tone = node.state ? STATE_TONE[node.state] : null;
  const showState = node.state && node.state !== "original";
  const icon = node.root ? ROOT_ICON[node.root] : node.is_dir ? open ? <FolderOpen /> : <Folder /> : fileIcon(node.kind);

  return (
    <button
      type="button"
      role="treeitem"
      aria-expanded={node.is_dir ? !!open : undefined}
      aria-selected={selected || isActive}
      title={node.path}
      onClick={() => {
        select(node.path);
        onActivate();
      }}
      data-path={node.path}
      className={cn(
        "group relative flex h-7 w-full cursor-pointer items-center gap-1.5 rounded-sm pe-2 text-start text-body outline-none",
        "transition-colors duration-(--dur-fast) ease-launch hover:bg-hover focus-visible:bg-hover",
        (selected || isActive) && "bg-press",
        isActive && "before:absolute before:inset-y-1 before:start-0 before:w-0.5 before:rounded-full before:bg-accent",
        node.root && "mt-1 h-8 font-semibold",
      )}
      style={{ paddingInlineStart: depth * INDENT + 6 }}
    >
      <span className={cn("inline-flex w-4 shrink-0 justify-center text-text-3 transition-transform duration-(--dur-fast)", open && "rotate-90 rtl:-rotate-90", !node.is_dir && "invisible")}>
        <ChevronRight size={14} strokeWidth={1.75} />
      </span>
      <span
        className={cn(
          "inline-flex shrink-0 [&_svg]:size-4 [&_svg]:stroke-[1.75]",
          node.root ? "text-text" : node.is_dir ? "text-siren-blue/80" : showState && tone ? TONE_TEXT[tone] : "text-text-3",
        )}
      >
        {icon}
      </span>
      <span
        className={cn(
          "min-w-0 flex-1 truncate",
          node.ghost ? "text-text-3 italic line-through decoration-danger/60" : showState && tone ? TONE_TEXT[tone] : node.root ? "text-text" : "text-text-2",
          (selected || isActive) && !showState && "text-text",
        )}
      >
        {node.name}
      </span>
      {!node.writable && node.root && (
        <Tooltip content={t("files:tree.readOnly")}>
          <span className="inline-flex text-text-3 [&_svg]:size-3.5">
            <Lock />
          </span>
        </Tooltip>
      )}
      {node.is_dir && node.changes > 0 && (
        <Tooltip content={t("files:tree.changesBelow", { count: node.changes })}>
          <span className="inline-flex h-4 min-w-4 items-center justify-center rounded-full bg-warn/15 px-1 font-mono text-micro text-warn">{node.changes}</span>
        </Tooltip>
      )}
      {showState && node.state && (
        <Tooltip content={t(`files:state.${node.state}`)}>
          <span className={cn("w-3.5 shrink-0 text-center font-mono text-micro font-semibold", tone && TONE_TEXT[tone])}>{t(`files:stateShort.${node.state}`)}</span>
        </Tooltip>
      )}
    </button>
  );
}
