import { Maximize2, Minimize2, Palette, RotateCcw, Search, Sparkles } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { Button, cn, EmptyState, IconButton, Input, Panel, SectionLabel, Select, Skeleton, Tag, toast, Toggle, ValueEditor } from "@/design";
import { modsApi } from "./api";
import { nums, scaleValue, showError, useResource } from "./hooks";
import { pick, useModsT } from "./i18n";
import type { GraphicsChange, GraphicsSchema, GraphicsValue, Preset } from "./ipc.gen";

type FileKind = "visualsettings" | "timecycle" | "weather";
type Txt = { en: string; ar?: string | null };
interface VsKey { key: string; category?: string; default?: number; description?: Txt }
interface TcParam { key: string; group: string; label?: Txt; featured?: boolean }
interface WParam { key: string; group: string; label?: Txt; featured?: boolean; range?: [number, number] | null }
const SHOW = 60;

function Curve({ base, cur }: { base: number[]; cur: number[] }) {
  const all = [...base, ...cur];
  const max = Math.max(1e-6, ...all.map(Math.abs));
  const pts = (v: number[]) => v.map((y, i) => `${(i / Math.max(1, v.length - 1)) * 100},${28 - (y / max) * 24}`).join(" ");
  return (
    <svg viewBox="0 0 100 30" preserveAspectRatio="none" className="h-8 w-36 shrink-0" aria-hidden>
      <polyline points={pts(base)} fill="none" stroke="var(--color-text-3)" strokeWidth="1" vectorEffect="non-scaling-stroke" strokeDasharray="2 2" />
      <polyline points={pts(cur)} fill="none" stroke="var(--color-siren-blue)" strokeWidth="1.5" vectorEffect="non-scaling-stroke" />
    </svg>
  );
}

function PresetCard({ p, busy, onToggle }: { p: Preset; busy: boolean; onToggle: (on: boolean) => void }) {
  const { lang } = useModsT();
  return (
    <Panel className={cn("flex flex-col gap-2 px-4 py-4 transition-shadow duration-(--dur-base)", p.applied && "shadow-[0_0_0_1px_var(--color-siren-blue),0_0_24px_var(--color-siren-blue-glow)]")} data-preset={p.id}>
      <div className="flex items-center gap-2">
        <Sparkles className={cn("size-4 shrink-0", p.applied ? "text-siren-blue" : "text-text-3")} />
        <span className="min-w-0 flex-1 truncate text-body font-semibold text-text">{pick(p.name, lang)}</span>
        <Toggle checked={p.applied} disabled={busy} label={pick(p.name, lang)} onCheckedChange={onToggle} />
      </div>
      <span className="line-clamp-2 text-small text-text-3">{pick(p.description, lang)}</span>
      <span className="font-mono text-[11px] text-text-3 tnum">{p.changes.length} × {[...new Set(p.changes.map((c) => c.file.split(":")[0]))].join(" · ")}</span>
    </Panel>
  );
}

export function GraphicsTab() {
  const { tm, lang } = useModsT();
  const api = modsApi();
  const schema = useResource<GraphicsSchema>(() => api.graphicsSchema(), [], true);
  const [file, setFile] = useState<FileKind>("visualsettings");
  const [cycle, setCycle] = useState("w_clear");
  const [region, setRegion] = useState("GLOBAL");
  const [weather, setWeather] = useState("CLEAR");
  const [query, setQuery] = useState("");
  const [full, setFull] = useState(false);
  const [busy, setBusy] = useState(false);
  const [draft, setDraft] = useState<Record<string, string>>({});
  const fileId = file === "timecycle" ? `timecycle:${cycle}` : file;
  const doc = useResource(() => api.graphicsDoc(fileId), [fileId], true);
  useEffect(() => setDraft({}), [fileId]);

  const sc = schema.data as unknown as { visualsettings: { keys: VsKey[]; default_safe_factor: number; categories: { id: string; label: Txt }[] }; timecycle: { params: TcParam[]; weathers: string[]; groups: { id: string; label: Txt }[]; default_safe_factor: number }; weather: { params: WParam[]; weathers: string[] } } | null;
  const values = useMemo(() => new Map((doc.data?.values ?? []).map((v) => [v.key, v])), [doc.data]);

  // Which keys this view shows, with label + featured flag.
  const rows = useMemo(() => {
    if (!sc || !doc.data) return [];
    const q = query.trim().toLowerCase();
    let out: { key: string; label: string; featured: boolean; v: GraphicsValue; range?: [number, number] | null; def?: number }[] = [];
    if (file === "visualsettings") {
      const defs = new Map(sc.visualsettings.keys.map((k) => [k.key.toLowerCase(), k]));
      const featured = new Set(["distantlights.size", "distantlights.streetlight.hdrintensity", "car.sirenlight.night.emissive.on", "car.headlights.global.headlightdistmult", "lights.cutoff.distance", "tonemapping.bright.filmic.w"]);
      out = doc.data.values.map((v) => {
        const d = defs.get(v.key.toLowerCase());
        return { key: v.key, label: v.key, featured: featured.has(v.key.toLowerCase()), v, def: d?.default };
      });
    } else if (file === "timecycle") {
      out = sc.timecycle.params.flatMap((p) => {
        const v = values.get(`${region}/${p.key}`);
        return v ? [{ key: v.key, label: p.label ? pick(p.label, lang) : p.key, featured: !!p.featured, v }] : [];
      });
    } else {
      out = sc.weather.params.flatMap((p) => {
        const v = values.get(`${weather}/${p.key}`);
        return v ? [{ key: v.key, label: p.label ? pick(p.label, lang) : p.key, featured: !!p.featured, v, range: p.range }] : [];
      });
    }
    return q ? out.filter((r) => r.key.toLowerCase().includes(q) || r.label.toLowerCase().includes(q)) : out;
  }, [sc, doc.data, values, file, region, weather, query, lang]);

  const featured = rows.filter((r) => r.featured);
  const rest = rows.filter((r) => !r.featured);
  const cur = (r: { key: string; v: GraphicsValue }) => draft[r.key] ?? r.v.current;
  const dirty = Object.keys(draft).length;
  const safeF = sc?.visualsettings.default_safe_factor ?? 3;

  const save = (changes: GraphicsChange[]) => {
    setBusy(true);
    api
      .graphicsApply(changes)
      .then(() => {
        setDraft({});
        doc.reload();
        toast({ tone: "ok", title: tm("graphics.saved") });
      })
      .catch(showError)
      .finally(() => setBusy(false));
  };
  const saveDraft = () =>
    save(Object.entries(draft).map(([key, value]) => ({ file: fileId, key, value: values.get(key)?.base === value ? null : value })));

  const preset = (p: Preset, on: boolean) => {
    setBusy(true);
    api
      .presetApply(p.id, on)
      .then(() => {
        schema.reload();
        doc.reload();
      })
      .catch(showError)
      .finally(() => setBusy(false));
  };

  /** One editor row: scalar → slider; multi-column (timecycle) → strength slider + curve. */
  const editor = (r: (typeof rows)[number]) => {
    const base = nums(r.v.base);
    const now = nums(cur(r));
    if (base.length > 1) {
      const ref = base.findIndex((b) => Math.abs(b) > 1e-9);
      const f = ref < 0 ? 1 : now[ref] / base[ref];
      return (
        <div key={r.key} className="flex items-center gap-4" data-key={r.key}>
          <div className="min-w-0 flex-1">
            <ValueEditor
              label={r.label}
              value={Number(f.toFixed(2))}
              defaultValue={1}
              onValueChange={(v) => setDraft((d) => ({ ...d, [r.key]: scaleValue(r.v.base, v) }))}
              min={0}
              max={3}
              step={0.05}
              safe={[1 / safeF, safeF]}
              decimals={2}
              unit="×"
              resetLabel={tm("graphics.reset")}
              outsideLabel={tm("graphics.outside")}
            />
          </div>
          <Curve base={base} cur={now} />
        </div>
      );
    }
    const b = base[0] ?? 0;
    const def = r.def ?? b;
    const v = now[0] ?? b;
    const [min, max] = r.range ?? [Math.min(0, def * safeF * 2, v), Math.max(def * safeF * 2, v * 1.25, 1)];
    return (
      <ValueEditor
        key={r.key}
        label={r.label}
        value={v}
        defaultValue={b}
        onValueChange={(x) => setDraft((d) => ({ ...d, [r.key]: String(Number(x.toFixed(4))) }))}
        min={min}
        max={max}
        step={max - min > 50 ? 1 : 0.01}
        safe={r.range ?? (def > 0 ? [def / safeF, def * safeF] : undefined)}
        decimals={max - min > 50 ? 0 : 2}
        resetLabel={tm("graphics.reset")}
        outsideLabel={tm("graphics.outside")}
      />
    );
  };

  const compact = (r: (typeof rows)[number]) => (
    <div key={r.key} className="flex items-center gap-3 py-1.5" data-key={r.key}>
      <span className={cn("min-w-0 flex-1 truncate font-mono text-small", r.v.edited || draft[r.key] ? "text-siren-blue" : "text-text-2")} title={r.key}>
        {r.label}
      </span>
      {nums(r.v.base).length > 1 && <Curve base={nums(r.v.base)} cur={nums(cur(r))} />}
      <Input className="w-40 font-mono text-small" value={cur(r).trim()} onChange={(e) => setDraft((d) => ({ ...d, [r.key]: e.target.value }))} aria-label={r.key} />
    </div>
  );

  const presets = schema.data?.presets ?? [];
  return (
    <div className="flex flex-col gap-5">
      <div className="flex flex-col gap-3">
        <SectionLabel rule trailing={<span className="text-small text-text-3">{tm("graphics.presetsLine")}</span>}>
          {tm("graphics.presets")}
        </SectionLabel>
        <div className="grid grid-cols-5 gap-3">
          {!schema.data ? Array.from({ length: 5 }, (_, i) => <Skeleton key={i} className="h-28" rounded="lg" />) : presets.map((p) => <PresetCard key={p.id} p={p} busy={busy} onToggle={(on) => preset(p, on)} />)}
        </div>
      </div>

      <Panel strong={full} className={cn("flex flex-col gap-4 p-5", full && "fixed inset-4 z-40 overflow-hidden")} data-graphics-editor>
        <div className="flex flex-wrap items-center gap-3">
          <Select
            label={tm("graphics.file.visualsettings")}
            value={file}
            onValueChange={(v) => setFile(v as FileKind)}
            options={(["visualsettings", "timecycle", "weather"] as const).map((f) => ({ value: f, label: tm(`graphics.file.${f}`) }))}
          />
          {file === "timecycle" && sc && (
            <>
              <Select label={tm("graphics.cycle")} value={cycle} onValueChange={setCycle} options={sc.timecycle.weathers.map((w) => ({ value: w, label: w.replace(/^w_/, "").toUpperCase() }))} />
              <Select label={tm("graphics.region")} value={region} onValueChange={setRegion} options={["GLOBAL", "URBAN"].map((r) => ({ value: r, label: r }))} />
            </>
          )}
          {file === "weather" && sc && <Select label={tm("graphics.weatherType")} value={weather} onValueChange={setWeather} options={sc.weather.weathers.map((w) => ({ value: w, label: w }))} />}
          <div className="w-60">
            <Input value={query} onChange={(e) => setQuery(e.target.value)} placeholder={tm("graphics.search")} icon={<Search />} aria-label={tm("graphics.search")} />
          </div>
          <span className="flex-1" />
          {dirty > 0 && <Tag tone="warn">{tm("graphics.unsaved", { count: dirty })}</Tag>}
          <Button variant="ghost" icon={<RotateCcw />} disabled={!dirty || busy} onClick={() => setDraft({})}>
            {tm("graphics.discard")}
          </Button>
          <Button variant="primary" disabled={!dirty || busy} onClick={saveDraft}>
            {tm("graphics.save")}
          </Button>
          <IconButton label={full ? tm("graphics.exitFullscreen") : tm("graphics.fullscreen")} onClick={() => setFull((f) => !f)}>
            {full ? <Minimize2 /> : <Maximize2 />}
          </IconButton>
        </div>
        {doc.data && !doc.data.available ? (
          <EmptyState icon={<Palette />} title={tm("graphics.unavailable")} line={doc.data.error?.detail ?? undefined} />
        ) : !doc.data || !sc ? (
          <div className="grid grid-cols-2 gap-6">
            {Array.from({ length: 6 }, (_, i) => (
              <Skeleton key={i} className="h-14" />
            ))}
          </div>
        ) : rows.length === 0 ? (
          <EmptyState icon={<Search />} title={tm("graphics.noResults")} />
        ) : (
          <div className={cn("grid grid-cols-[1fr_1fr] gap-x-8 gap-y-5", full ? "min-h-0 flex-1 overflow-y-auto pe-2" : "")}>
            {featured.length > 0 && (
              <div className="col-span-2 flex flex-col gap-4">
                <SectionLabel rule>{tm("graphics.featured")}</SectionLabel>
                <div className="grid grid-cols-2 gap-x-8 gap-y-5">{featured.map(editor)}</div>
              </div>
            )}
            <div className="col-span-2 flex flex-col gap-1">
              <SectionLabel rule trailing={<span className="font-mono text-small text-text-3 tnum">{tm("graphics.shown", { shown: Math.min(SHOW, rest.length), total: rest.length })}</span>}>
                {tm("graphics.all")}
              </SectionLabel>
              <div className="grid grid-cols-2 gap-x-8 divide-line">{rest.slice(0, SHOW).map(compact)}</div>
            </div>
          </div>
        )}
      </Panel>
    </div>
  );
}
