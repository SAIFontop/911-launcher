import { Box, Crosshair, Lock, Plus, RotateCcw, Search, X } from "lucide-react";
import { useEffect, useState } from "react";
import { Button, cn, EmptyState, Input, Panel, SectionLabel, Select, Skeleton, Tag, toast, ValueEditor } from "@/design";
import { modsApi } from "./api";
import { base64ToBytes, parseGlb, type Mesh } from "./glb";
import { GlbView } from "./GlbView";
import { decimalsOf, showError, useResource } from "./hooks";
import { useModsT } from "./i18n";
import type { WeaponChange, WeaponInfo } from "./ipc.gen";

const LOCAL = "__local__";
const pretty = (name: string) => name.replace(/^WEAPON_/, "").replace(/_/g, " ");

function Preview({ weapon }: { weapon: string }) {
  const { tm } = useModsT();
  const [mesh, setMesh] = useState<Mesh | null>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    let alive = true;
    setMesh(null);
    setFailed(false);
    modsApi()
      .weaponPreview(weapon)
      .then((p) => alive && setMesh(parseGlb(base64ToBytes(p.glb_base64))))
      .catch(() => alive && setFailed(true));
    return () => {
      alive = false;
    };
  }, [weapon]);
  return (
    <div className="relative h-56 overflow-hidden rounded-md border border-line" style={{ background: "radial-gradient(80% 90% at 50% 40%, rgba(47,123,255,0.10), transparent 70%)" }}>
      {mesh ? (
        <GlbView mesh={mesh} label={tm("weapons.preview")} />
      ) : failed ? (
        <div className="flex h-full flex-col items-center justify-center gap-2 text-small text-text-3">
          <Box className="size-6 stroke-[1.5]" />
          {tm("weapons.noPreview")}
        </div>
      ) : (
        <Skeleton className="h-full" />
      )}
      <span className="pointer-events-none absolute start-3 bottom-2 text-[11px] text-text-3">{mesh ? `${tm("weapons.drag")} · ${mesh.triangles} ▲` : ""}</span>
    </div>
  );
}

export function WeaponsTab() {
  const { tm } = useModsT();
  const api = modsApi();
  const view = useResource(() => api.weapons(), [], true);
  const [query, setQuery] = useState("");
  const [sel, setSel] = useState<string | null>(null);
  const [draft, setDraft] = useState<Record<string, number>>({});
  const [ctx, setCtx] = useState(LOCAL);
  const [newServer, setNewServer] = useState("");
  const [busy, setBusy] = useState(false);

  const weapons = view.data?.weapons ?? [];
  const list = weapons.filter((w) => !query || w.name.toLowerCase().includes(query.toLowerCase()));
  const w: WeaponInfo | undefined = weapons.find((x) => x.name === sel) ?? weapons[0];
  useEffect(() => setDraft({}), [w?.name]);

  const privates = view.data?.private_servers ?? [];
  const value = (k: string, base: string, edited?: string | null) => draft[k] ?? Number(edited ?? base);
  const dirty = Object.keys(draft).length;

  const apply = (reset = false) => {
    if (!w) return;
    const changes: WeaponChange[] = reset
      ? w.stats.filter((s) => s.edited != null).map((s) => ({ weapon: w.name, stat: s.key, value: null }))
      : Object.entries(draft).map(([stat, v]) => ({ weapon: w.name, stat, value: String(v) }));
    setBusy(true);
    api
      .weaponApply({ server_key: ctx === LOCAL ? null : ctx, local: ctx === LOCAL }, changes)
      .then(() => {
        setDraft({});
        view.reload();
        toast({ tone: "ok", title: tm("weapons.applied"), description: pretty(w.name) });
      })
      .catch(showError)
      .finally(() => setBusy(false));
  };

  const addServer = () => {
    const k = newServer.trim();
    if (!k) return;
    api
      .settings()
      .then((s) => api.saveSettings({ ...s, private_servers: [...new Set([...(s.private_servers ?? []), k])] }))
      .then(() => {
        setNewServer("");
        view.reload();
      })
      .catch(showError);
  };
  const removeServer = (k: string) =>
    api
      .settings()
      .then((s) => api.saveSettings({ ...s, private_servers: (s.private_servers ?? []).filter((x) => x !== k) }))
      .then(() => {
        if (ctx === k) setCtx(LOCAL);
        view.reload();
      })
      .catch(showError);

  if (view.data && !view.data.available) return <EmptyState icon={<Crosshair />} title={tm("weapons.unavailable")} line={view.data.error?.detail ?? undefined} />;

  return (
    <div className="flex flex-col gap-4">
      {/* The lock: clearly labelled, always visible. */}
      <Panel className="flex items-center gap-4 px-5 py-4 shadow-[0_0_0_1px_rgba(255,176,32,0.35)]" data-weapons-lock>
        <span className="inline-flex size-10 shrink-0 items-center justify-center rounded-md bg-warn/15 text-warn [&_svg]:size-5">
          <Lock />
        </span>
        <div className="flex min-w-0 flex-1 flex-col">
          <span className="text-body font-semibold text-text">{tm("weapons.lock")}</span>
          <span className="text-small text-text-2">{tm("weapons.lockLine")}</span>
        </div>
        <div className="flex shrink-0 flex-col gap-2">
          <div className="flex flex-wrap items-center justify-end gap-1.5">
            <span className="text-small text-text-3">{tm("weapons.private")}</span>
            {privates.map((k) => (
              <Tag key={k} mono className="gap-1">
                {k}
                <button type="button" aria-label={`${tm("profiles.delete")} ${k}`} className="cursor-pointer text-text-3 hover:text-danger" onClick={() => removeServer(k)}>
                  <X className="size-3" />
                </button>
              </Tag>
            ))}
          </div>
          <form
            className="flex items-center gap-2"
            onSubmit={(e) => {
              e.preventDefault();
              addServer();
            }}
          >
            <Input value={newServer} onChange={(e) => setNewServer(e.target.value)} placeholder={tm("weapons.serverKey")} aria-label={tm("weapons.serverKey")} />
            <Button type="submit" variant="ghost" icon={<Plus />} disabled={!newServer.trim()}>
              {tm("weapons.add")}
            </Button>
          </form>
        </div>
      </Panel>

      <div className="grid grid-cols-[280px_1fr] gap-4">
        <Panel className="flex max-h-[560px] flex-col gap-2 p-3">
          <Input value={query} onChange={(e) => setQuery(e.target.value)} placeholder={tm("weapons.search")} icon={<Search />} aria-label={tm("weapons.search")} />
          <div className="flex flex-col overflow-y-auto">
            {!view.data
              ? Array.from({ length: 8 }, (_, i) => <Skeleton key={i} className="my-1 h-9" />)
              : list.map((x) => {
                  const edited = x.stats.filter((s) => s.edited != null).length;
                  return (
                    <button
                      key={x.name}
                      type="button"
                      onClick={() => setSel(x.name)}
                      className={cn(
                        "flex cursor-pointer items-center gap-2 rounded-md px-3 py-2 text-start text-body transition-colors duration-(--dur-fast)",
                        w?.name === x.name ? "bg-siren-blue/12 text-text" : "text-text-2 hover:bg-hover",
                      )}
                    >
                      <span className="min-w-0 flex-1 truncate">{pretty(x.name)}</span>
                      {edited > 0 && <span className="size-1.5 rounded-full bg-siren-red" aria-label={tm("weapons.edited", { count: edited })} />}
                    </button>
                  );
                })}
          </div>
        </Panel>

        {w ? (
          <Panel className="flex flex-col gap-4 p-5">
            <div className="flex items-center gap-3">
              <div className="flex min-w-0 flex-1 flex-col">
                <span className="font-display text-h2 font-semibold tracking-[0.02em] text-text uppercase">{pretty(w.name)}</span>
                <span className="truncate font-mono text-small text-text-3">{[w.model, w.group].filter(Boolean).join(" · ")}</span>
              </div>
              <Select
                label={tm("weapons.for")}
                value={ctx}
                onValueChange={setCtx}
                options={[{ value: LOCAL, label: tm("weapons.local") }, ...privates.map((k) => ({ value: k, label: k }))]}
              />
            </div>
            <div className="grid grid-cols-[1fr_320px] gap-5">
              <div className="flex flex-col gap-4">
                {w.stats.map((s) => {
                  const base = Number(s.base);
                  const min = s.min ?? 0;
                  const max = s.max ?? Math.max(1, base * 4);
                  const dec = Math.max(decimalsOf(s.base) ? 2 : 0, 0);
                  return (
                    <ValueEditor
                      key={s.key}
                      label={tm(`weapons.stat.${s.key}`, { defaultValue: s.key })}
                      value={value(s.key, s.base, s.edited)}
                      defaultValue={base}
                      onValueChange={(v) => setDraft((d) => ({ ...d, [s.key]: v }))}
                      min={min}
                      max={max}
                      step={dec ? (max - min > 50 ? 0.5 : 0.01) : 1}
                      safe={[Math.max(min, base * 0.5), Math.min(max, base * 2 || max)]}
                      decimals={dec}
                      resetLabel={tm("weapons.reset")}
                      outsideLabel={tm("weapons.outside")}
                    />
                  );
                })}
              </div>
              <div className="flex flex-col gap-3">
                <SectionLabel>{tm("weapons.preview")}</SectionLabel>
                <Preview weapon={w.name} />
                <div className="mt-auto flex items-center gap-2">
                  <Button variant="ghost" icon={<RotateCcw />} disabled={busy || !w.stats.some((s) => s.edited != null)} onClick={() => apply(true)}>
                    {tm("weapons.reset")}
                  </Button>
                  <span className="flex-1" />
                  <Button variant="primary" disabled={busy || !dirty} onClick={() => apply()}>
                    {tm("weapons.apply")}
                  </Button>
                </div>
              </div>
            </div>
          </Panel>
        ) : (
          <Skeleton className="h-[520px]" rounded="lg" />
        )}
      </div>
    </div>
  );
}
