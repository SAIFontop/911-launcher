import { RotateCcw, SlidersHorizontal } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button, Input, Popover, PopoverContent, PopoverTrigger, SectionLabel, Select, Tag, Toggle, cn, type SelectOption } from "@/design";
import { activeFilterCount, ALL, DEFAULT_FILTERS, toggleTag, type FilterState } from "./adapt";
import type { EndpointKind, Facets, Framework, SortKey } from "./api";

const SORTS: SortKey[] = ["relevance", "players", "ping", "upvotes", "name"];
const KINDS: EndpointKind[] = ["direct", "relay", "cdn_proxy", "private"];
const FRAMEWORKS: Framework[] = ["QBCore", "Qbox", "ESX", "vRP", "ND", "Standalone", "Unknown"];

interface FilterBarProps {
  value: FilterState;
  onChange(next: FilterState): void;
  facets: Facets | undefined;
  /** Shown at the end of the bar: "1,204 servers · 3 ms". */
  summary?: string;
}

const nf = new Intl.NumberFormat();

/** Sort + the common filters inline; the rest in a popover (DESIGN.md §9 "شريط فلاتر"). */
export function FilterBar({ value, onChange, facets, summary }: FilterBarProps) {
  const { t } = useTranslation();
  const set = <K extends keyof FilterState>(k: K, v: FilterState[K]) => onChange({ ...value, [k]: v });
  const more = activeFilterCount(value);

  const withCount = (all: string, list: { value: string; count: number }[] | undefined): SelectOption[] => [
    { value: ALL, label: all },
    ...(list ?? []).map((c) => ({
      value: c.value,
      label: (
        <span className="flex w-full items-center gap-3">
          <span className="font-mono uppercase">{c.value}</span>
          <span className="ms-auto font-mono text-small text-text-3 tnum">{nf.format(c.count)}</span>
        </span>
      ),
    })),
  ];

  return (
    <div className="flex flex-wrap items-center gap-2">
      <Select
        label={t("srv.sort.label")}
        value={value.sort}
        onValueChange={(v) => set("sort", v as SortKey)}
        options={SORTS.map((s) => ({ value: s, label: t(`srv.sort.${s}`) }))}
        className="w-36 min-w-0"
      />
      <Select
        label={t("srv.filter.country")}
        value={value.country}
        onValueChange={(v) => set("country", v)}
        options={withCount(t("srv.filter.allCountries"), facets?.countries)}
        className="w-32 min-w-0"
      />
      <Select
        label={t("srv.filter.language")}
        value={value.language}
        onValueChange={(v) => set("language", v)}
        options={withCount(t("srv.filter.allLanguages"), facets?.languages)}
        className="w-32 min-w-0"
      />
      <Select
        label={t("srv.filter.framework")}
        value={value.framework}
        onValueChange={(v) => set("framework", v as Framework | typeof ALL)}
        options={[
          { value: ALL, label: t("srv.filter.allFrameworks") },
          ...FRAMEWORKS.map((f) => ({ value: f, label: f === "Unknown" ? t("srv.fw.Unknown") : f })),
        ]}
        className="w-32 min-w-0"
      />
      <Select
        label={t("srv.filter.route")}
        value={value.kind}
        onValueChange={(v) => set("kind", v as EndpointKind | typeof ALL)}
        options={[{ value: ALL, label: t("srv.filter.allRoutes") }, ...KINDS.map((k) => ({ value: k, label: t(`server.kind.${k}`) }))]}
        className="w-32 min-w-0"
      />
      <Popover>
        <PopoverTrigger asChild>
          <Button variant="secondary" icon={<SlidersHorizontal />}>
            {t("srv.filter.more")}
            {more > 0 && <span className="ms-1 rounded-full bg-accent px-1.5 font-mono text-micro text-accent-ink tnum">{more}</span>}
          </Button>
        </PopoverTrigger>
        <PopoverContent width={360} className="flex flex-col gap-4 p-4">
          <div className="flex flex-col gap-1">
            {(
              [
                ["hideFull", "srv.filter.hideFull"],
                ["hideEmpty", "srv.filter.hideEmpty"],
                ["hideAllowlisted", "srv.filter.hideAllowlisted"],
                ["favoritesOnly", "srv.filter.favoritesOnly"],
              ] as const
            ).map(([k, label]) => (
              <div key={k} className="flex h-9 items-center justify-between">
                <span className="text-body text-text-2">{t(label)}</span>
                <Toggle checked={value[k]} onCheckedChange={(on) => set(k, on)} label={t(label)} />
              </div>
            ))}
            <div className="flex h-11 items-center justify-between gap-4">
              <span className="text-body text-text-2">{t("srv.filter.minPlayers")}</span>
              <Input
                inputMode="numeric"
                pattern="[0-9]*"
                aria-label={t("srv.filter.minPlayers")}
                value={value.minPlayers || ""}
                onChange={(e) => set("minPlayers", Math.min(4096, Number(e.target.value.replace(/\D/g, "")) || 0))}
                className="w-24 font-mono"
              />
            </div>
          </div>
          {!!facets?.tags.length && (
            <div className="flex flex-col gap-2">
              <SectionLabel>{t("srv.filter.tags")}</SectionLabel>
              <div className="flex max-h-40 flex-wrap gap-1.5 overflow-y-auto">
                {facets.tags.slice(0, 32).map((tag) => {
                  const on = value.tags.includes(tag.value.toLowerCase());
                  return (
                    <button key={tag.value} type="button" onClick={() => set("tags", toggleTag(value.tags, tag.value))} className="cursor-pointer">
                      <Tag tone={on ? "accent" : "neutral"} className={cn(on && "border-accent/50")}>
                        {tag.value}
                      </Tag>
                    </button>
                  );
                })}
              </div>
            </div>
          )}
        </PopoverContent>
      </Popover>
      {more > 0 && (
        <Button variant="ghost" icon={<RotateCcw />} onClick={() => onChange({ ...DEFAULT_FILTERS, query: value.query, sort: value.sort })}>
          {t("srv.filter.reset")}
        </Button>
      )}
      {summary && <span className="ms-auto text-small text-text-3 tnum">{summary}</span>}
    </div>
  );
}
