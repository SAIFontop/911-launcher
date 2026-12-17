import { LayoutGrid, List, Radar, RefreshCw, Search, SearchX, Star, WifiOff } from "lucide-react";
import { useMemo, useRef, useState, type UIEvent } from "react";
import { useTranslation } from "react-i18next";
import { Button, DataTable, EmptyState, IconButton, Input, PageHeader, Panel, ServerCard, Skeleton, Tag, cn } from "@/design";
import { useSelectedServer } from "@/app/useSelectedServer";
import { pingLevel } from "@/lib/format";
import { DEFAULT_FILTERS, errorKey, rowToSummary, type FilterState } from "./adapt";
import { hasBackend, type ServerRow } from "./api";
import { FilterBar } from "./FilterBar";
import { useDebounced, useFacets, useListUpdates, useRefreshAll, useServerList, useServersStatus } from "./queries";
import { ServerDetails } from "./ServerDetails";

type ViewMode = "grid" | "list";
const VIEW_KEY = "l911.servers.view";
const PING_TEXT = { ok: "text-ok", warn: "text-warn", danger: "text-danger", unknown: "text-text-3" } as const;
const nf = new Intl.NumberFormat();

function savedView(): ViewMode {
  try {
    return localStorage.getItem(VIEW_KEY) === "list" ? "list" : "grid";
  } catch {
    return "grid";
  }
}

/** Servers (DESIGN.md §9): banner grid + filter bar + details drawer, and a compact list mode. */
export function ServersPage() {
  const { t } = useTranslation();
  const { entry } = useSelectedServer();
  const [search, setSearch] = useState("");
  const [filters, setFilters] = useState<FilterState>(DEFAULT_FILTERS);
  const [view, setViewState] = useState<ViewMode>(savedView);
  const [open, setOpen] = useState<ServerRow | null>(null);
  const query = useDebounced(search.trim());
  const effective = useMemo(() => ({ ...filters, query }), [filters, query]);

  const list = useServerList(effective);
  const facets = useFacets();
  const status = useServersStatus();
  const refresh = useRefreshAll();
  useListUpdates();

  const rows = useMemo(() => list.data?.pages.flatMap((p) => p.rows) ?? [], [list.data]);
  const first = list.data?.pages[0];
  const backend = hasBackend();
  const refreshing = refresh.isPending || !!status.data?.refreshing;

  const setView = (v: ViewMode) => {
    setViewState(v);
    try {
      localStorage.setItem(VIEW_KEY, v);
    } catch {
      /* preference only */
    }
  };

  const scroller = useRef<HTMLDivElement>(null);
  const onScroll = (e: UIEvent<HTMLDivElement>) => {
    const el = e.currentTarget;
    if (el.scrollHeight - el.scrollTop - el.clientHeight < 600 && list.hasNextPage && !list.isFetchingNextPage) void list.fetchNextPage();
  };

  const description =
    facets.data && facets.data.total > 0
      ? t("srv.summary", { servers: nf.format(facets.data.total), players: nf.format(facets.data.players_online) })
      : t("pages.servers.description");

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <PageHeader
        icon={<Radar />}
        title={t("nav.servers")}
        description={description}
        art={entry ? { seed: entry.server.key, color: entry.color, bannerUrl: entry.server.banner_url } : null}
        tools={
          <>
            <Input
              icon={<Search />}
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder={t("srv.search")}
              aria-label={t("srv.search")}
              className="w-80"
              autoFocus
            />
            <div className="glass flex items-center rounded-md p-0.5">
              <IconButton label={t("srv.view.grid")} active={view === "grid"} onClick={() => setView("grid")}>
                <LayoutGrid />
              </IconButton>
              <IconButton label={t("srv.view.list")} active={view === "list"} onClick={() => setView("list")}>
                <List />
              </IconButton>
            </div>
            <IconButton label={refreshing ? t("srv.refreshing") : t("srv.refresh")} onClick={() => refresh.mutate()} disabled={!backend || refreshing}>
              <RefreshCw className={cn(refreshing && "animate-spin")} />
            </IconButton>
          </>
        }
      />

      <div className="px-10 pt-5 pb-4">
        <FilterBar
          value={filters}
          onChange={setFilters}
          facets={facets.data}
          summary={first ? t("srv.results", { total: nf.format(first.total), ms: (first.took_ms ?? 0).toFixed(1) }) : undefined}
        />
      </div>

      <div ref={scroller} onScroll={onScroll} className="min-h-0 flex-1 overflow-y-auto px-10 pb-10">
        {!backend ? (
          <Panel className="flex h-full items-center justify-center">
            <EmptyState icon={<WifiOff />} title={t("srv.offline.title")} line={t("srv.offline.line")} />
          </Panel>
        ) : list.isLoading || (!first?.total && !status.data?.count && !status.data?.last_error) ? (
          <LoadingGrid view={view} />
        ) : !rows.length && !status.data?.count ? (
          <Panel className="flex h-full items-center justify-center">
            <EmptyState
              icon={<WifiOff />}
              title={t("srv.noList.title")}
              line={status.data?.last_error ? t(errorKey({ code: status.data.last_error })) : t("srv.noList.line")}
              action={
                <Button variant="secondary" icon={<RefreshCw />} onClick={() => refresh.mutate()} disabled={refreshing}>
                  {t("srv.refresh")}
                </Button>
              }
            />
          </Panel>
        ) : !rows.length ? (
          <Panel className="flex h-full items-center justify-center">
            <EmptyState
              icon={<SearchX />}
              title={t("srv.empty.title")}
              line={t("srv.empty.line")}
              action={
                <Button
                  variant="secondary"
                  onClick={() => {
                    setSearch("");
                    setFilters(DEFAULT_FILTERS);
                  }}
                >
                  {t("srv.filter.reset")}
                </Button>
              }
            />
          </Panel>
        ) : view === "grid" ? (
          <Grid rows={rows} openKey={open?.key ?? null} onOpen={setOpen} />
        ) : (
          <Rows rows={rows} onOpen={setOpen} />
        )}
        {list.isFetchingNextPage && <LoadingGrid view={view} few />}
      </div>

      <ServerDetails
        serverKey={open?.key ?? null}
        preview={open ? { name: open.project_name ?? open.name_plain, color: open.color, bannerUrl: open.banner_url ?? null } : null}
        onClose={() => setOpen(null)}
      />
    </div>
  );
}

function Grid({ rows, openKey, onOpen }: { rows: ServerRow[]; openKey: string | null; onOpen(r: ServerRow): void }) {
  const { t } = useTranslation();
  return (
    <div className="grid grid-cols-[repeat(auto-fill,minmax(320px,1fr))] gap-4">
      {rows.map((r) => (
        <div key={r.key} className="relative">
          <ServerCard entry={rowToSummary(r)} size="large" selected={r.key === openKey} onSelect={() => onOpen(r)} />
          <div className="pointer-events-none absolute inset-x-5 top-4 flex items-center gap-1.5">
            {r.country && (
              <Tag mono className="bg-glass-strong">
                {r.country}
              </Tag>
            )}
            {r.framework !== "Unknown" && r.framework !== "Standalone" && <Tag className="bg-glass-strong">{r.framework}</Tag>}
            {r.endpoint_kind && r.endpoint_kind !== "direct" && <Tag className="bg-glass-strong">{t(`server.kind.${r.endpoint_kind}`)}</Tag>}
            {r.favorite && (
              <Tag tone="warn" className="ms-auto bg-glass-strong">
                <Star size={12} strokeWidth={2} className="fill-current" />
              </Tag>
            )}
          </div>
        </div>
      ))}
    </div>
  );
}

function Rows({ rows, onOpen }: { rows: ServerRow[]; onOpen(r: ServerRow): void }) {
  const { t } = useTranslation();
  return (
    <DataTable
      rows={rows}
      rowKey={(r) => r.key}
      onRowClick={onOpen}
      maxHeight={100_000}
      columns={[
        {
          key: "name",
          header: t("srv.col.name"),
          cell: (r) => (
            <span className="flex min-w-0 items-center gap-2">
              <span className="size-2 shrink-0 rounded-full" style={{ background: r.color }} />
              <span className="truncate text-text">{r.project_name ?? r.name_plain}</span>
              {r.favorite && <Star size={12} strokeWidth={2} className="shrink-0 fill-current text-warn" />}
            </span>
          ),
        },
        {
          key: "players",
          header: t("srv.col.players"),
          mono: true,
          align: "end",
          width: "96px",
          cell: (r) => (
            <span>
              {r.clients}
              <span className="text-text-3">/{r.max_clients}</span>
            </span>
          ),
        },
        {
          key: "ping",
          header: t("srv.col.ping"),
          mono: true,
          align: "end",
          width: "72px",
          cell: (r) => <span className={PING_TEXT[pingLevel(r.ping_ms ?? null)]}>{r.ping_ms ?? "—"}</span>,
        },
        { key: "country", header: t("srv.col.country"), mono: true, width: "84px", cell: (r) => r.country ?? "—" },
        {
          key: "framework",
          header: t("srv.col.framework"),
          width: "120px",
          cell: (r) => (r.framework === "Unknown" ? <span className="text-text-3">—</span> : r.framework),
        },
        { key: "route", header: t("srv.col.route"), width: "140px", cell: (r) => (r.endpoint_kind ? t(`server.kind.${r.endpoint_kind}`) : "—") },
        { key: "build", header: t("srv.col.build"), mono: true, align: "end", width: "80px", cell: (r) => r.enforce_build ?? "—" },
      ]}
    />
  );
}

function LoadingGrid({ view, few }: { view: ViewMode; few?: boolean }) {
  const n = few ? 3 : 9;
  if (view === "list")
    return (
      <div className="flex flex-col gap-2 pt-2">
        {Array.from({ length: few ? 3 : 12 }, (_, i) => (
          <Skeleton key={i} className="h-11" />
        ))}
      </div>
    );
  return (
    <div className="grid grid-cols-[repeat(auto-fill,minmax(320px,1fr))] gap-4 pt-4">
      {Array.from({ length: n }, (_, i) => (
        <Skeleton key={i} className="h-[180px]" rounded="lg" />
      ))}
    </div>
  );
}
