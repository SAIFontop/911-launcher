import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowLeft, FileCode, Gamepad2, Keyboard, MemoryStick, RotateCcw, Save, Search, Settings2, SlidersHorizontal, Sun, Wand2 } from "lucide-react";
import { memo, useCallback, useEffect, useMemo, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Button, cn, DataTable, EmptyState, IconButton, Input, Panel, SectionLabel, Select, Skeleton, Slider, StatusPill, Tag, toast, Toggle, Tooltip, type Column } from "@/design";
import { call, errorCode, fkeys } from "./api";
import type { SchemaBundle, SettingDef, VisualDoc, VisualEntry, VisualKind, VsKeyDef, VsSchema } from "./ipc.gen";
import { decimalsFor, formatNumber, IMPACT_TONE, tx, vsRange, vsSafe } from "./model";
import { fileTab, useFilesUi } from "./store";
import { useErrorText } from "./strings";
import { useGtaformatsUnavailable } from "@/lib/build";

const KIND_ICON: Record<VisualKind, ReactNode> = {
  gta5_settings: <Gamepad2 />,
  visualsettings: <Sun />,
  fivem_cfg: <Keyboard />,
  citizenfx_ini: <Settings2 />,
};

type Pending = Record<string, string>;

/** Full-screen visual editor (DESIGN.md §9: "visual editors open full screen"). */
export function VisualEditor() {
  const kind = useFilesUi((s) => s.visual);
  useEffect(() => {
    if (!kind) return;
    // Escape closes the editor unless a dialog, menu or list opened on top of it handles it.
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      const above = [...document.querySelectorAll("[role=dialog],[role=listbox],[role=menu]")].some((el) => !el.matches("[data-testid=visual-editor]"));
      if (!above) useFilesUi.getState().openVisual(null);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [kind]);
  if (!kind) return null;
  return (
    <div
      role="dialog"
      aria-modal="true"
      data-testid="visual-editor"
      className="fixed inset-x-0 top-titlebar bottom-0 z-40 flex flex-col bg-bg animate-pop-in"
    >
      {/* siren light on the edges, very faint */}
      <div aria-hidden className="pointer-events-none absolute inset-0 -z-0 bg-[radial-gradient(60%_50%_at_0%_0%,rgba(255,45,85,0.07),transparent),radial-gradient(60%_50%_at_100%_0%,rgba(47,123,255,0.07),transparent)]" />
      <Editor key={kind} kind={kind} />
    </div>
  );
}

function Editor({ kind }: { kind: VisualKind }) {
  const { t, i18n } = useTranslation();
  const qc = useQueryClient();
  const errText = useErrorText();
  const close = () => useFilesUi.getState().openVisual(null);
  const openTab = useFilesUi((s) => s.open);
  const doc = useQuery({ queryKey: fkeys.visual(kind), queryFn: () => call("visualGet", kind), retry: false });
  const schema = useQuery({ queryKey: fkeys.schema, queryFn: () => call("visualSchema"), staleTime: Infinity });
  const [pending, setPending] = useState<Pending>({});
  const [query, setQuery] = useState("");
  const [changedOnly, setChangedOnly] = useState(false);
  const n = Object.keys(pending).length;

  const onChange = useCallback((key: string, value: string, original: string) => {
    setPending((p) => {
      const next = { ...p };
      if (value === original) delete next[key];
      else next[key] = value;
      return next;
    });
  }, []);

  const save = useMutation({
    mutationFn: () => call("visualSet", kind, Object.entries(pending).map(([key, value]) => ({ key, value })), doc.data?.hash ?? null),
    onSuccess: (d) => {
      qc.setQueryData(fkeys.visual(kind), d);
      setPending({});
      toast({ tone: "ok", title: t("files:visual.saved", { count: n }), description: t("files:save.backedUp") });
      void qc.invalidateQueries({ queryKey: fkeys.doc(d.path) });
      void qc.invalidateQueries({ queryKey: ["files", "backups"] });
      void qc.invalidateQueries({ queryKey: ["files", "tree"] });
    },
    onError: (e) => {
      if (errorCode(e) === "files.conflict") void qc.invalidateQueries({ queryKey: fkeys.visual(kind) });
      toast({ tone: "danger", title: t("files:save.failed"), description: errText(e) });
    },
  });

  // Creating visualsettings.dat copies the game's own (inside update.rpf): needs gtaformats.
  const noSidecar = useGtaformatsUnavailable();
  const create = useMutation({
    mutationFn: () => call("visualCreate", kind),
    onSuccess: (d) => {
      qc.setQueryData(fkeys.visual(kind), d);
      toast({ tone: "ok", title: t("files:visual.created"), description: d.path });
      void qc.invalidateQueries({ queryKey: ["files"] });
    },
    onError: (e) => toast({ tone: "danger", title: t("files:visual.createFailed"), description: errText(e) }),
  });

  const d = doc.data;
  const s = schema.data;

  return (
    <div className="relative flex min-h-0 flex-1 flex-col">
      {/* header */}
      <header className="flex h-20 shrink-0 items-center gap-4 border-b border-line px-8">
        <IconButton label={t("files:visual.back")} onClick={close} shortcut="Esc">
          <ArrowLeft className="rtl:rotate-180" />
        </IconButton>
        <span className="glass inline-flex size-11 shrink-0 items-center justify-center rounded-md text-text [&_svg]:size-5 [&_svg]:stroke-[1.75]">{KIND_ICON[kind]}</span>
        <div className="flex min-w-0 flex-col gap-0.5">
          <h2 className="font-display text-h2 font-semibold tracking-[0.02em] text-text uppercase">{t(`files:visual.kind.${kind}`)}</h2>
          <span className="truncate font-mono text-micro text-text-3" title={d?.path}>
            {d?.path ?? "…"}
          </span>
        </div>
        <div className="flex-1" />
        {d?.exists && (
          <>
            <Input
              icon={<Search />}
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder={t("files:visual.search")}
              aria-label={t("files:visual.search")}
              className="h-9 w-64"
            />
            <label className="flex shrink-0 items-center gap-2 text-small whitespace-nowrap text-text-2">
              <Toggle checked={changedOnly} onCheckedChange={setChangedOnly} label={t("files:visual.changedOnly")} />
              {t("files:visual.changedOnly")}
            </label>
            <Button
              variant="ghost"
              size="sm"
              icon={<FileCode />}
              onClick={() => {
                openTab(fileTab(d.path));
                close();
              }}
            >
              {t("files:visual.asText")}
            </Button>
          </>
        )}
      </header>

      {(doc.isLoading || schema.isLoading) && <BodySkeleton />}
      {doc.isError && (
        <div className="flex flex-1 items-center justify-center">
          <EmptyState icon={KIND_ICON[kind]} title={t("files:visual.loadFailed")} line={errText(doc.error)} />
        </div>
      )}
      {d && !d.exists && (
        <div className="flex flex-1 items-center justify-center">
          <EmptyState
            icon={<Wand2 />}
            title={t("files:visual.missingTitle")}
            line={
              d.can_create && noSidecar
                ? t(`files:visual.createNeedsSidecar.${noSidecar}`)
                : d.can_create
                  ? t("files:visual.createLine")
                  : t("files:visual.missingLine")
            }
            action={
              d.can_create && !noSidecar ? (
                <Button variant="primary" icon={<Wand2 />} disabled={create.isPending} onClick={() => create.mutate()} data-testid="visual-create">
                  {create.isPending ? t("files:visual.creating") : t("files:visual.create")}
                </Button>
              ) : undefined
            }
          />
        </div>
      )}
      {d?.exists && s && (
        <Body kind={kind} doc={d} schema={s} pending={pending} onChange={onChange} query={query.trim().toLowerCase()} changedOnly={changedOnly} lang={i18n.language} />
      )}

      {/* footer */}
      {d?.exists && (
        <footer className="glass-strong flex h-16 shrink-0 items-center gap-4 border-t border-line px-8">
          <span className={cn("text-body", n ? "text-text" : "text-text-3")}>{n ? t("files:visual.pending", { count: n }) : t("files:visual.noChanges")}</span>
          <span className="text-small text-text-3">{t("files:visual.inPlace")}</span>
          <div className="flex-1" />
          <Button variant="ghost" disabled={!n || save.isPending} onClick={() => setPending({})}>
            {t("files:visual.discard")}
          </Button>
          <Button variant="primary" icon={<Save />} disabled={!n || save.isPending || !d.writable} onClick={() => save.mutate()} data-testid="visual-save">
            {save.isPending ? t("files:save.saving") : t("files:visual.save")}
          </Button>
        </footer>
      )}
    </div>
  );
}

function BodySkeleton() {
  return (
    <div className="flex flex-1 gap-6 px-8 py-6">
      <div className="flex w-56 flex-col gap-2">
        {Array.from({ length: 7 }, (_, i) => (
          <Skeleton key={i} className="h-9" />
        ))}
      </div>
      <div className="flex flex-1 flex-col gap-3">
        {Array.from({ length: 5 }, (_, i) => (
          <Skeleton key={i} className="h-20" rounded="lg" />
        ))}
      </div>
    </div>
  );
}

/* ------------------------------------------------------------------ layout: nav + sections */

interface Section {
  id: string;
  label: string;
  rows: ReactNode[];
  count: number;
  changed: number;
}

interface BodyProps {
  kind: VisualKind;
  doc: VisualDoc;
  schema: SchemaBundle;
  pending: Pending;
  onChange(key: string, value: string, original: string): void;
  query: string;
  changedOnly: boolean;
  lang: string;
}

function Body(props: BodyProps) {
  const { t } = useTranslation();
  const sections = useSections(props);
  const [active, setActive] = useState<string | null>(null);
  const current = sections.find((s) => s.id === active) ?? sections[0];
  const searching = props.query !== "" || props.changedOnly;
  const noMatch = searching && sections.every((s) => s.rows.length === 0);

  return (
    <div className="flex min-h-0 flex-1">
      <nav aria-label={t("files:visual.sections")} className="flex w-60 shrink-0 flex-col gap-0.5 overflow-y-auto border-e border-line px-3 py-4">
        {sections.map((s) => (
          <button
            key={s.id}
            type="button"
            onClick={() => setActive(s.id)}
            className={cn(
              "relative flex h-9 cursor-pointer items-center gap-2 rounded-md px-3 text-start text-body transition-colors duration-(--dur-fast) ease-launch",
              s.id === current?.id && !searching ? "bg-press text-text before:absolute before:inset-y-2 before:start-0 before:w-0.5 before:rounded-full before:bg-accent" : "text-text-2 hover:bg-hover hover:text-text",
              s.count === 0 && "opacity-40",
            )}
          >
            <span className="min-w-0 flex-1 truncate">{s.label}</span>
            {s.changed > 0 && <span className="size-1.5 rounded-full bg-accent shadow-[0_0_8px_var(--color-accent-glow)]" />}
            <span className="font-mono text-micro text-text-3 tnum">{s.count}</span>
          </button>
        ))}
      </nav>
      <div className="min-h-0 flex-1 overflow-y-auto px-8 py-6" data-testid="visual-body">
        {searching ? (
          sections
            .filter((s) => s.rows.length > 0)
            .map((s) => <SectionBlock key={s.id} label={s.label} rows={s.rows.slice(0, 120)} />)
        ) : current ? (
          <SectionBlock label={current.label} rows={current.rows} />
        ) : null}
        {noMatch && <EmptyState icon={<Search />} title={t("files:visual.noMatch")} />}
      </div>
    </div>
  );
}

function SectionBlock({ label, rows }: { label: string; rows: ReactNode[] }) {
  return (
    <section className="mb-8 max-w-[880px]">
      <SectionLabel rule className="mb-3">
        {label}
      </SectionLabel>
      <Panel className="divide-y divide-line overflow-hidden">{rows}</Panel>
    </section>
  );
}

function useSections({ kind, doc, schema, pending, onChange, query, changedOnly, lang }: BodyProps): Section[] {
  const { t } = useTranslation();
  return useMemo(() => {
    const byKey = new Map(doc.entries.map((e) => [e.key.toLowerCase(), e]));
    const match = (key: string, ...texts: string[]) =>
      (!changedOnly || key in pending) && (!query || key.toLowerCase().includes(query) || texts.some((x) => x.toLowerCase().includes(query)));

    if (kind === "gta5_settings") {
      const g = schema.gta5_settings;
      const used = new Set<string>();
      const out: Section[] = g.groups.map((grp) => {
        const defs = g.keys.filter((k) => k.group === grp.id && byKey.has(k.path.toLowerCase()));
        defs.forEach((k) => used.add(k.path.toLowerCase()));
        const visible = defs.filter((k) => match(k.path, tx(k.label, lang), tx(k.description, lang)));
        return {
          id: grp.id,
          label: tx(grp.label, lang),
          count: defs.length,
          changed: defs.filter((k) => byKey.get(k.path.toLowerCase())!.key in pending).length,
          rows: visible.map((k) => {
            const e = byKey.get(k.path.toLowerCase())!;
            return <SettingRow key={e.key} def={k} entry={e} value={pending[e.key] ?? e.value} onChange={onChange} lang={lang} />;
          }),
        };
      });
      const rest = doc.entries.filter((e) => !used.has(e.key.toLowerCase()));
      out.push(plainSection("other", t("files:visual.other"), rest, pending, onChange, match));
      return out.filter((s) => s.count > 0);
    }

    if (kind === "visualsettings") {
      const vs = schema.visualsettings;
      const defs = new Map(vs.keys.map((k) => [k.key.toLowerCase(), k]));
      const seen = new Set<string>();
      const groups = new Map<string, VisualEntry[]>();
      for (const e of doc.entries) {
        const lk = e.key.toLowerCase();
        if (seen.has(lk)) continue; // duplicates are edited together (backend changes every occurrence)
        seen.add(lk);
        const cat = defs.get(lk)?.category ?? categoryOf(vs, e.key);
        groups.set(cat, [...(groups.get(cat) ?? []), e]);
      }
      return vs.categories
        .map((c) => {
          const list = groups.get(c.id) ?? [];
          const visible = list.filter((e) => match(e.key, tx(defs.get(e.key.toLowerCase())?.description, lang)));
          return {
            id: c.id,
            label: tx(c.label, lang),
            count: list.length,
            changed: list.filter((e) => e.key in pending).length,
            rows: visible.map((e) => <VsRow key={e.key} entry={e} def={defs.get(e.key.toLowerCase())} schema={vs} value={pending[e.key] ?? e.value} onChange={onChange} lang={lang} />),
          };
        })
        .filter((s) => s.count > 0);
    }

    if (kind === "fivem_cfg") {
      const convars = doc.entries.filter((e) => e.key.startsWith("convar:"));
      const binds = doc.entries.filter((e) => e.key.startsWith("bind:"));
      const sec = plainSection("convars", t("files:visual.convars"), convars, pending, onChange, match, (k) => k.slice("convar:".length));
      return [sec, { id: "binds", label: t("files:visual.binds"), count: binds.length, changed: 0, rows: binds.length ? [<BindsTable key="binds" binds={binds.filter((b) => match(b.key, ...b.extra))} />] : [] }];
    }

    // CitizenFX.ini: one section per [Section].
    const bySection = new Map<string, VisualEntry[]>();
    for (const e of doc.entries) {
      const s = e.key.includes("/") ? e.key.slice(0, e.key.indexOf("/")) : "";
      bySection.set(s, [...(bySection.get(s) ?? []), e]);
    }
    return [...bySection].map(([s, list]) => plainSection(`ini:${s}`, s || t("files:visual.other"), list, pending, onChange, match, (k) => k.slice(k.indexOf("/") + 1)));
  }, [kind, doc, schema, pending, onChange, query, changedOnly, lang, t]);
}

function categoryOf(vs: VsSchema, key: string): string {
  const lk = key.toLowerCase();
  let best = { id: "other", len: 0 };
  for (const c of vs.categories) for (const p of c.prefixes) if (lk.startsWith(p) && p.length > best.len) best = { id: c.id, len: p.length };
  return best.id;
}

function plainSection(
  id: string,
  label: string,
  list: VisualEntry[],
  pending: Pending,
  onChange: BodyProps["onChange"],
  match: (key: string, ...texts: string[]) => boolean,
  display: (key: string) => string = (k) => k,
): Section {
  return {
    id,
    label,
    count: list.length,
    changed: list.filter((e) => e.key in pending).length,
    rows: list.filter((e) => match(e.key, e.value)).map((e) => <TextRow key={e.key} entry={e} label={display(e.key)} value={pending[e.key] ?? e.value} onChange={onChange} />),
  };
}

/* ------------------------------------------------------------------ rows */

function RowShell({ changed, children }: { changed: boolean; children: ReactNode }) {
  return (
    <div className={cn("relative flex items-center gap-6 px-5 py-3.5 transition-colors duration-(--dur-fast)", changed && "bg-accent/[0.04]")} data-changed={changed || undefined}>
      {changed && <span aria-hidden className="absolute inset-y-3 start-0 w-0.5 rounded-full bg-accent shadow-[0_0_8px_var(--color-accent-glow)]" />}
      {children}
    </div>
  );
}

function NumberField({ value, onCommit, invalid, label }: { value: string; onCommit(v: string): void; invalid?: boolean; label: string }) {
  const [draft, setDraft] = useState(value);
  useEffect(() => setDraft(value), [value]);
  const commit = () => {
    const v = draft.trim();
    if (v !== value && v !== "" && !Number.isNaN(Number(v))) onCommit(v);
    else setDraft(value);
  };
  return (
    <Input
      value={draft}
      inputMode="decimal"
      aria-label={label}
      invalid={invalid}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => e.key === "Enter" && commit()}
      className="h-8 w-28 px-2.5 [&_input]:text-end [&_input]:font-mono [&_input]:text-small"
    />
  );
}

const SettingRow = memo(function SettingRow({ def, entry, value, onChange, lang }: { def: SettingDef; entry: VisualEntry; value: string; onChange: BodyProps["onChange"]; lang: string }) {
  const { t } = useTranslation();
  const label = tx(def.label, lang);
  const set = (v: string) => onChange(entry.key, v, entry.value);
  const changed = value !== entry.value;
  const vram = def.vram?.points.find((p) => p.value === value)?.mb;
  const num = Number(value);
  const isNum = (def.type === "int" || def.type === "float") && def.min != null && def.max != null;
  const step = def.step ?? (def.type === "int" ? 1 : 0.01);

  let control: ReactNode;
  if (def.readonly) control = <span className="max-w-64 truncate font-mono text-small text-text-2">{value}</span>;
  else if (def.type === "bool") control = <Toggle checked={value === "true"} onCheckedChange={(c) => set(c ? "true" : "false")} label={label} />;
  else if (def.type === "enum" && def.options?.length)
    control = <Select value={value} onValueChange={set} label={label} options={def.options.map((o) => ({ value: o.value, label: tx(o.label, lang) }))} className="h-9 min-w-40" />;
  else if (isNum)
    control = (
      <div className="flex w-80 items-center gap-3">
        <Slider value={Number.isNaN(num) ? def.min! : num} min={def.min!} max={def.max!} step={step} label={label} onValueChange={(v) => set(def.type === "int" ? String(Math.round(v)) : v.toFixed(decimalsFor(step)))} />
        <NumberField value={value} onCommit={set} label={label} />
      </div>
    );
  else control = <TextField value={value} onCommit={set} label={label} />;

  return (
    <RowShell changed={changed}>
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <div className="flex items-center gap-2">
          <span className="text-body font-medium text-text">{label}</span>
          {def.impact !== "none" && (
            <Tag tone={IMPACT_TONE[def.impact]} className="h-5 px-1.5 text-micro">
              {t(`files:impact.${def.impact}`)}
            </Tag>
          )}
          {vram != null && (
            <Tooltip content={def.vram?.confidence === "observed" ? t("files:visual.vramObserved") : t("files:visual.vramGuess")}>
              <Tag icon={<MemoryStick />} className="h-5 px-1.5 text-micro" mono>
                {t("files:visual.vram", { mb: vram })}
              </Tag>
            </Tooltip>
          )}
          {def.confidence === "guess" && <ConfidenceTag />}
        </div>
        <Tooltip content={<span className="block max-w-80 whitespace-normal">{tx(def.description, lang)}</span>}>
          <span className="truncate text-small text-text-2">{tx(def.description, lang)}</span>
        </Tooltip>
      </div>
      {control}
      <ResetButton show={changed} onReset={() => set(entry.value)} />
    </RowShell>
  );
});

const VsRow = memo(function VsRow({ entry, def, schema, value, onChange, lang }: { entry: VisualEntry; def: VsKeyDef | undefined; schema: VsSchema; value: string; onChange: BodyProps["onChange"]; lang: string }) {
  const { t } = useTranslation();
  const set = (v: string) => onChange(entry.key, v, entry.value);
  const changed = value !== entry.value;
  const num = Number(value.replace(/f$/i, ""));
  const isNum = !Number.isNaN(num);
  const range = isNum ? vsRange(num, def, schema) : null;
  const safe = vsSafe(def, schema);
  const outside = isNum && safe ? num < safe[0] || num > safe[1] : false;
  const shipped = def?.default;

  return (
    <RowShell changed={changed}>
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <div className="flex items-center gap-2">
          <span className="truncate font-mono text-small text-text" title={entry.key}>
            {entry.key}
          </span>
          {def?.impact && def.impact !== "none" && (
            <Tag tone={IMPACT_TONE[def.impact]} className="h-5 px-1.5 text-micro">
              {t(`files:impact.${def.impact}`)}
            </Tag>
          )}
          {def?.confidence === "guess" && <ConfidenceTag />}
        </div>
        <span className="truncate text-small text-text-2">{def ? tx(def.description, lang) : t("files:visual.unknownKey")}</span>
        {(outside || shipped != null) && (
          <span className={cn("text-micro", outside ? "text-warn" : "text-text-3")}>
            {outside ? t("files:visual.outsideSafe", { min: formatNumber(safe![0]), max: formatNumber(safe![1]) }) : t("files:visual.shipped", { value: formatNumber(shipped!) })}
          </span>
        )}
      </div>
      {range ? (
        <div className="flex w-80 items-center gap-3">
          <Slider value={num} min={range.min} max={range.max} step={range.step} safe={range.safe} label={entry.key} onValueChange={(v) => set(formatNumber(Number(v.toFixed(decimalsFor(range.step)))))} />
          <NumberField value={value} onCommit={set} invalid={outside} label={entry.key} />
        </div>
      ) : (
        <TextField value={value} onCommit={set} label={entry.key} />
      )}
      <ResetButton show={changed || (shipped != null && isNum && num !== shipped)} onReset={() => set(changed ? entry.value : formatNumber(shipped!))} shipped={!changed} />
    </RowShell>
  );
});

const TextRow = memo(function TextRow({ entry, label, value, onChange }: { entry: VisualEntry; label: string; value: string; onChange: BodyProps["onChange"] }) {
  const set = (v: string) => onChange(entry.key, v, entry.value);
  const changed = value !== entry.value;
  const bool = entry.value === "true" || entry.value === "false";
  return (
    <RowShell changed={changed}>
      <span className="min-w-0 flex-1 truncate font-mono text-small text-text" title={label}>
        {label}
      </span>
      {bool ? <Toggle checked={value === "true"} onCheckedChange={(c) => set(c ? "true" : "false")} label={label} /> : <TextField value={value} onCommit={set} label={label} wide />}
      <ResetButton show={changed} onReset={() => set(entry.value)} />
    </RowShell>
  );
});

function TextField({ value, onCommit, label, wide }: { value: string; onCommit(v: string): void; label: string; wide?: boolean }) {
  const [draft, setDraft] = useState(value);
  useEffect(() => setDraft(value), [value]);
  const commit = () => (draft !== value ? onCommit(draft) : undefined);
  return (
    <Input
      value={draft}
      aria-label={label}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => e.key === "Enter" && commit()}
      className={cn("h-8 [&_input]:font-mono [&_input]:text-small", wide ? "w-96" : "w-80")}
    />
  );
}

function ResetButton({ show, onReset, shipped }: { show: boolean; onReset(): void; shipped?: boolean }) {
  const { t } = useTranslation();
  return (
    <IconButton label={shipped ? t("files:visual.resetShipped") : t("files:visual.reset")} onClick={onReset} disabled={!show} className={cn("size-8", !show && "invisible")}>
      <RotateCcw />
    </IconButton>
  );
}

function ConfidenceTag() {
  const { t } = useTranslation();
  return (
    <Tooltip content={t("files:visual.guessHint")}>
      <Tag className="h-5 px-1.5 text-micro text-text-3" icon={<SlidersHorizontal />}>
        {t("files:visual.guess")}
      </Tag>
    </Tooltip>
  );
}

function BindsTable({ binds }: { binds: VisualEntry[] }) {
  const { t } = useTranslation();
  const columns: Column<VisualEntry>[] = [
    { key: "key", header: t("files:visual.bind.key"), cell: (b) => <span className="font-mono text-small text-text">{b.extra[3]}</span>, width: "120px" },
    { key: "device", header: t("files:visual.bind.device"), cell: (b) => b.extra[2], width: "120px" },
    { key: "action", header: t("files:visual.bind.action"), cell: (b) => <span className="font-mono text-small">{b.extra[4]}</span> },
    { key: "resource", header: t("files:visual.bind.resource"), cell: (b) => b.extra[1] || "—", width: "160px" },
    { key: "line", header: t("files:visual.bind.line"), cell: (b) => b.line, align: "end", mono: true, width: "72px" },
  ];
  return (
    <div className="p-3">
      <StatusPill tone="neutral" className="mb-3">
        {t("files:visual.bindsReadOnly")}
      </StatusPill>
      <DataTable columns={columns} rows={binds} rowKey={(b) => b.key} maxHeight={420} />
    </div>
  );
}
