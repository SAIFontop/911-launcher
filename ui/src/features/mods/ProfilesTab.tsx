import { Camera, Check, Plus, Sparkles, Trash2 } from "lucide-react";
import { useState } from "react";
import { Button, cn, Dialog, Input, Panel, PROFILE_ICON, Select, Skeleton, StatusPill, Tag, toast, Toggle } from "@/design";
import { modsApi } from "./api";
import { showError, useResource } from "./hooks";
import { useModsT } from "./i18n";
import type { Profile, ProfileKind } from "./ipc.gen";

const KINDS: ProfileKind[] = ["Play", "Photo", "Performance", "Custom"];

function ProfileCard({ p, busy, onActivate, onDelete }: { p: Profile; busy: boolean; onActivate: () => void; onDelete: () => void }) {
  const { tm } = useModsT();
  const kind = p.kind ?? "Custom";
  const Icon = PROFILE_ICON[kind];
  const name = p.builtin ? tm(`profiles.names.${p.id}`, { defaultValue: p.name }) : p.name;
  const settings = p.settings_overrides?.length ?? 0;
  const visual = p.visual_overrides?.length ?? 0;
  const autoEmpty = p.source === "perf_auto" && settings === 0;
  return (
    <Panel
      data-profile={p.id}
      className={cn("flex flex-col gap-4 px-5 py-5 transition-shadow duration-(--dur-base)", p.active && "shadow-[0_0_0_1px_var(--color-siren-red),0_0_32px_var(--color-siren-red-glow)]")}
    >
      <div className="flex items-start gap-3">
        <span className={cn("inline-flex size-11 shrink-0 items-center justify-center rounded-md [&_svg]:size-5 [&_svg]:stroke-[1.75]", p.active ? "bg-siren-red/15 text-siren-red" : "glass text-text-2")}>
          <Icon />
        </span>
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className="truncate font-display text-h2 font-semibold tracking-[0.02em] text-text uppercase">{name}</span>
          <span className="truncate text-small text-text-3">{tm(`profiles.kind.${kind}`)}</span>
        </div>
        {p.active ? <StatusPill tone="ok">{tm("profiles.active")}</StatusPill> : p.builtin && <Tag>{tm("profiles.builtin")}</Tag>}
      </div>
      <div className="flex flex-wrap gap-2">
        {p.source === "perf_auto" && (
          <Tag tone="blue" icon={<Sparkles />}>
            {autoEmpty ? tm("profiles.autoEmpty") : tm("profiles.auto")}
          </Tag>
        )}
        {p.keep_mods ? <Tag>{tm("profiles.keep")}</Tag> : <Tag tone="accent">{tm("profiles.mods", { count: p.mods?.length ?? 0 })}</Tag>}
        {settings > 0 && <Tag>{tm("profiles.settings", { count: settings })}</Tag>}
        {visual > 0 && <Tag>{tm("profiles.visual", { count: visual })}</Tag>}
      </div>
      {(p.settings_overrides?.length ?? 0) > 0 && (
        <div className="flex flex-col gap-1 rounded-md border border-line px-3 py-2">
          {p.settings_overrides!.slice(0, 4).map((s) => (
            <div key={s.key} className="flex items-center gap-3 text-small">
              <span className="min-w-0 flex-1 truncate text-text-2">{s.key.replace("graphics/", "")}</span>
              <span className="font-mono text-text tnum">{s.value}</span>
            </div>
          ))}
          {p.settings_overrides!.length > 4 && <span className="text-[11px] text-text-3">{tm("install.more", { count: p.settings_overrides!.length - 4 })}</span>}
        </div>
      )}
      <div className="flex items-center gap-2 text-small text-text-3">
        <Camera className="size-4" />
        {p.screenshots?.length ? tm("profiles.shots") + ` · ${p.screenshots.length}` : tm("profiles.noShots")}
      </div>
      <div className="mt-auto flex items-center gap-2">
        <Button variant="secondary" icon={p.active ? <Check /> : undefined} disabled={busy || p.active || autoEmpty} onClick={onActivate} className="flex-1">
          {p.active ? tm("profiles.active") : tm("profiles.activate")}
        </Button>
        {!p.builtin && (
          <Button variant="ghost" icon={<Trash2 />} disabled={busy} onClick={onDelete} aria-label={tm("profiles.delete")}>
            {tm("profiles.delete")}
          </Button>
        )}
      </div>
    </Panel>
  );
}

export function ProfilesTab() {
  const { tm } = useModsT();
  const api = modsApi();
  const profiles = useResource(() => api.profiles(), [], true);
  const [busy, setBusy] = useState(false);
  const [creating, setCreating] = useState(false);
  const [name, setName] = useState("");
  const [kind, setKind] = useState<ProfileKind>("Play");
  const [current, setCurrent] = useState(true);

  const activate = (p: Profile) => {
    setBusy(true);
    api
      .profileActivate(p.id!)
      .then(() => {
        profiles.reload();
        toast({ tone: "ok", title: tm("profiles.activated"), description: p.builtin ? tm(`profiles.names.${p.id}`, { defaultValue: p.name }) : p.name });
      })
      .catch(showError)
      .finally(() => setBusy(false));
  };
  const remove = (p: Profile) => {
    api
      .profileDelete(p.id!)
      .then(() => {
        profiles.reload();
        toast({ tone: "ok", title: tm("profiles.deleted"), description: p.name });
      })
      .catch(showError);
  };
  const save = () => {
    api
      .profileSave({ id: "", name: name.trim(), kind, mods: [], keep_mods: !current, settings_overrides: [], visual_overrides: [] })
      .then(() => {
        setCreating(false);
        setName("");
        profiles.reload();
        toast({ tone: "ok", title: tm("profiles.saved") });
      })
      .catch(showError);
  };

  return (
    <div className="flex flex-col gap-4">
      <div className="flex justify-end">
        <Button variant="secondary" icon={<Plus />} onClick={() => setCreating(true)}>
          {tm("profiles.new")}
        </Button>
      </div>
      {!profiles.data ? (
        <div className="grid grid-cols-3 gap-4">
          {Array.from({ length: 3 }, (_, i) => (
            <Skeleton key={i} className="h-64" rounded="lg" />
          ))}
        </div>
      ) : (
        <div className="grid grid-cols-3 gap-4">
          {profiles.data.map((p) => (
            <ProfileCard key={p.id} p={p} busy={busy} onActivate={() => activate(p)} onDelete={() => remove(p)} />
          ))}
        </div>
      )}
      <Dialog
        open={creating}
        onOpenChange={setCreating}
        title={tm("profiles.new")}
        closeLabel={tm("install.cancel")}
        footer={
          <>
            <Button variant="ghost" onClick={() => setCreating(false)}>
              {tm("install.cancel")}
            </Button>
            <Button variant="primary" disabled={!name.trim()} onClick={save}>
              {tm("profiles.save")}
            </Button>
          </>
        }
      >
        <div className="flex flex-col gap-4">
          <label className="flex flex-col gap-1.5">
            <span className="text-small text-text-2">{tm("profiles.name")}</span>
            <Input value={name} onChange={(e) => setName(e.target.value)} autoFocus />
          </label>
          <Select label={tm("profiles.type")} value={kind} onValueChange={(v) => setKind(v as ProfileKind)} options={KINDS.map((k) => ({ value: k, label: tm(`profiles.kind.${k}`) }))} />
          <div className="flex items-start gap-3">
            <div className="flex flex-1 flex-col">
              <span className="text-body text-text">{tm("profiles.current")}</span>
              <span className="text-small text-text-3">{tm("profiles.currentLine")}</span>
            </div>
            <Toggle checked={current} onCheckedChange={setCurrent} label={tm("profiles.current")} />
          </div>
        </div>
      </Dialog>
    </div>
  );
}
