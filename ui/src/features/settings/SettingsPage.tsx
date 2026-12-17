import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { Bell, Check, FolderCog, FolderOpen, HardDrive, Languages, Lock, Palette, Play, RefreshCw, RotateCcw, Settings, Volume2, type LucideIcon } from "lucide-react";
import { useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Button, cn, LiveDot, PageHeader, Panel, SectionLabel, Skeleton, Slider, StatusPill, Tag, Toggle, toast } from "@/design";
import { ACCENTS, SOUND_EVENTS, usePrefs, type Accent, type Language } from "@/app/store";
import { useSelectedServer } from "@/app/useSelectedServer";
import { UpdatePanel } from "@/features/about/AboutPage";
import { useCacheInfo } from "@/features/repair/hooks";
import { formatBytes } from "@/features/repair/model";
import { useAppInfo } from "@/lib/build";
import { asIpcError, hasBackend } from "@/lib/ipc/backend";
import { commands as core, type FiveMPaths, type PathOverrides } from "@/lib/ipc/core.gen";
import { playCue } from "@/lib/sound";

type SectionKey = "general" | "appearance" | "paths" | "cache" | "sounds" | "updates";

const SECTIONS: Array<{ id: SectionKey; icon: LucideIcon }> = [
  { id: "general", icon: Languages },
  { id: "appearance", icon: Palette },
  { id: "paths", icon: FolderCog },
  { id: "cache", icon: HardDrive },
  { id: "sounds", icon: Volume2 },
  { id: "updates", icon: RefreshCw },
];

const ACCENT_SWATCH: Record<Accent, string> = {
  siren: "#FF2D55",
  blue: "#2F7BFF",
  amber: "#FFB020",
  mint: "#2EE59D",
  family: "#1FDCB0",
};

/* ---------------------------------------------------------------- settings sections (backend) */

interface AppSection {
  paths: PathOverrides;
  run_in_tray: boolean;
  [k: string]: unknown;
}
interface RepairSection {
  cache_limit_mb: number;
  full_cache_limit_gb: number;
  preflight_auto_clean: boolean;
  scan_on_start: boolean;
  [k: string]: unknown;
}
const APP_DEFAULTS: AppSection = { paths: {}, run_in_tray: true };
const REPAIR_DEFAULTS: RepairSection = { cache_limit_mb: 2048, full_cache_limit_gb: 30, preflight_auto_clean: false, scan_on_start: true };

function useErrorText() {
  const { t, i18n } = useTranslation();
  return (e: unknown) => {
    const err = asIpcError(e);
    return i18n.exists(err.message_key) ? t(err.message_key) : (err.detail ?? err.code);
  };
}

/**
 * One `settings/<section>.json` file. Changes show at once and are written ~350 ms later, merged
 * onto what is on disk then, so a slider drag is one write and other writers' fields survive.
 */
function useSection<T extends object>(section: string, defaults: T) {
  const { t } = useTranslation();
  const errText = useErrorText();
  const qc = useQueryClient();
  const key = ["settings", section];
  const q = useQuery({
    queryKey: key,
    queryFn: async () => (hasBackend() ? ({ ...defaults, ...((await core.coreSettingsGet(section)) as T) } as T) : defaults),
    staleTime: Infinity,
  });
  const pending = useRef<Partial<T>>({});
  const timer = useRef<number | undefined>(undefined);
  const write = async (patch: Partial<T>) => {
    const current = (await core.coreSettingsGet(section)) as T;
    const saved = (await core.coreSettingsSet(section, { ...current, ...patch } as never)) as T;
    qc.setQueryData(key, { ...defaults, ...saved });
    return saved;
  };
  const save = (patch: Partial<T>, now = false): Promise<T | null> => {
    qc.setQueryData<T>(key, (old) => ({ ...(old ?? defaults), ...patch }));
    if (!hasBackend()) return Promise.resolve(null);
    pending.current = { ...pending.current, ...patch };
    window.clearTimeout(timer.current);
    const flush = () => {
      const p = pending.current;
      pending.current = {};
      return write(p).catch((e) => {
        toast({ tone: "danger", title: t("settings.saveFailed"), description: errText(e) });
        void qc.invalidateQueries({ queryKey: key });
        return null;
      });
    };
    if (now) return flush();
    return new Promise((resolve) => {
      timer.current = window.setTimeout(() => void flush().then(resolve), 350);
    });
  };
  return { data: q.data, save };
}

/* ---------------------------------------------------------------- layout pieces */

function Row({ title, line, children }: { title: ReactNode; line?: ReactNode; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-4 border-b border-line py-6 first:pt-2 last:border-b-0 last:pb-2">
      <div className="flex flex-col gap-1">
        <h3 className="text-body font-semibold text-text">{title}</h3>
        {line && <p className="text-small text-text-2">{line}</p>}
      </div>
      {children}
    </div>
  );
}

/** Title + line on the start side, one control on the end side. */
function InlineRow({ title, line, children, testId }: { title: ReactNode; line?: ReactNode; children: ReactNode; testId?: string }) {
  return (
    <div className="flex items-center gap-6 border-b border-line py-5 first:pt-2 last:border-b-0 last:pb-2" data-testid={testId}>
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <h3 className="text-body font-semibold text-text">{title}</h3>
        {line && <p className="text-small text-text-2">{line}</p>}
      </div>
      <div className="flex shrink-0 items-center gap-3">{children}</div>
    </div>
  );
}

function SliderRow({
  title,
  line,
  value,
  display,
  min,
  max,
  step,
  onChange,
  disabled,
}: {
  title: ReactNode;
  line?: ReactNode;
  value: number;
  display: string;
  min: number;
  max: number;
  step: number;
  onChange(v: number): void;
  disabled?: boolean;
}) {
  return (
    <div className={cn("flex flex-col gap-3 border-b border-line py-5 first:pt-2 last:border-b-0 last:pb-2", disabled && "pointer-events-none opacity-40")}>
      <div className="flex items-end gap-6">
        <div className="flex min-w-0 flex-1 flex-col gap-1">
          <h3 className="text-body font-semibold text-text">{title}</h3>
          {line && <p className="text-small text-text-2">{line}</p>}
        </div>
        <span className="font-mono text-h2 font-medium tnum text-text">{display}</span>
      </div>
      <Slider value={value} min={min} max={max} step={step} onValueChange={onChange} label={typeof title === "string" ? title : undefined} />
    </div>
  );
}

function OptionCard({
  selected,
  onClick,
  children,
  lang,
}: {
  selected: boolean;
  onClick(): void;
  children: ReactNode;
  lang?: string;
}) {
  return (
    <button
      type="button"
      lang={lang}
      aria-pressed={selected}
      onClick={onClick}
      className={cn(
        "relative flex h-20 flex-1 cursor-pointer flex-col items-start justify-center gap-1 rounded-md border px-5 text-start",
        "transition-[border-color,background-color,box-shadow] duration-(--dur-base) ease-launch",
        selected ? "border-accent bg-hover shadow-ring-accent" : "border-line bg-glass hover:border-line-strong hover:bg-hover",
      )}
    >
      {selected && (
        <span className="absolute top-3 end-3 inline-flex size-5 items-center justify-center rounded-full bg-accent text-accent-ink">
          <Check size={13} strokeWidth={2.5} />
        </span>
      )}
      {children}
    </button>
  );
}

/* ---------------------------------------------------------------- general */

function General() {
  const { t } = useTranslation();
  const language = usePrefs((s) => s.language);
  const setLanguage = usePrefs((s) => s.setLanguage);
  const app = useSection<AppSection>("app", APP_DEFAULTS);
  const langs: Language[] = ["en", "ar"];
  return (
    <>
      <Row title={t("settings.language.title")} line={t("settings.language.line")}>
        <div className="flex gap-3">
          {langs.map((l) => (
            <OptionCard key={l} selected={language === l} onClick={() => setLanguage(l)} lang={l}>
              {/* Native names: the same in every UI language. */}
              <span className="text-h2 font-semibold text-text">{t(`languages.${l}.native`)}</span>
              <span className="font-mono text-micro text-text-3">{t(`languages.${l}.dir`)}</span>
            </OptionCard>
          ))}
        </div>
      </Row>
      <InlineRow title={t("settings.tray.title")} line={t("settings.tray.line")} testId="settings-tray">
        {app.data ? (
          <Toggle checked={app.data.run_in_tray} onCheckedChange={(v) => void app.save({ run_in_tray: v })} label={t("settings.tray.title")} />
        ) : (
          <Skeleton className="h-6 w-11" rounded="full" />
        )}
      </InlineRow>
    </>
  );
}

/* ---------------------------------------------------------------- appearance */

function AccentPreview() {
  const { t } = useTranslation();
  const [on, setOn] = useState(true);
  return (
    <div className="glass flex items-center gap-8 overflow-hidden rounded-lg p-5">
      {/* mini rail */}
      <div className="flex w-14 flex-col items-center gap-2 rounded-md border border-line bg-bg-raised py-3">
        {[Play, Bell, Settings].map((I, i) => (
          <span key={i} className={cn("relative flex h-9 w-full items-center justify-center", i === 0 ? "text-text" : "text-text-3")}>
            {i === 0 && (
              <span className="absolute inset-y-1.5 start-0 w-[3px] rounded-e-full bg-accent shadow-[0_0_12px_var(--color-accent)]" />
            )}
            <I size={18} strokeWidth={1.75} />
          </span>
        ))}
      </div>
      <div className="flex flex-1 flex-col gap-4">
        <span
          aria-hidden
          className="relative inline-flex h-12 w-[176px] items-center gap-2.5 overflow-hidden rounded-md bg-accent px-5 font-display text-[18px] font-bold tracking-[0.08em] text-accent-ink uppercase shadow-[0_0_22px_var(--color-accent-glow)]"
        >
          <Play className="size-5 fill-current" strokeWidth={1.75} />
          {t("play.button.play")}
        </span>
        <div className="flex items-center gap-4">
          <Toggle checked={on} onCheckedChange={setOn} label={t("settings.accent.preview")} />
          <span className="h-1.5 w-32 overflow-hidden rounded-full bg-line-strong">
            <span className="block h-full w-2/3 rounded-full bg-accent" />
          </span>
          <LiveDot tone="accent" />
        </div>
      </div>
    </div>
  );
}

function Appearance() {
  const { t } = useTranslation();
  const accent = usePrefs((s) => s.accent);
  const setAccent = usePrefs((s) => s.setAccent);
  return (
    <>
      <Row title={t("settings.accent.title")} line={t("settings.accent.line")}>
        <div className="flex gap-3">
          {ACCENTS.map((a) => (
            <OptionCard key={a} selected={accent === a} onClick={() => setAccent(a)}>
              <span className="flex items-center gap-3">
                <span
                  className="size-5 rounded-full"
                  style={{ background: ACCENT_SWATCH[a], boxShadow: `0 0 14px ${ACCENT_SWATCH[a]}66` }}
                />
                <span className="text-body font-semibold text-text">{t(`settings.accent.${a}`)}</span>
              </span>
            </OptionCard>
          ))}
        </div>
      </Row>
      <Row title={t("settings.accent.preview")}>
        <AccentPreview />
      </Row>
      <Row title={t("settings.motion.title")} line={t("settings.motion.line")}>
        <span className="text-small text-text-3">{t("settings.motion.system")}</span>
      </Row>
    </>
  );
}

/* ---------------------------------------------------------------- game paths */

type PathKey = keyof PathOverrides;
const PATH_KEYS: PathKey[] = ["fivem_app", "citizenfx_dir", "gta_path", "gta_path_cl2"];

const MOCK_PATHS: FiveMPaths = {
  fivem_app: "C:\\Users\\you\\AppData\\Local\\FiveM\\FiveM.app",
  fivem_app_source: "default",
  fivem_exe: "C:\\Users\\you\\AppData\\Local\\FiveM\\FiveM.exe",
  fivem_exe_exists: true,
  citizenfx_dir: "C:\\Users\\you\\AppData\\Roaming\\CitizenFX",
  citizenfx_ini: "C:\\Users\\you\\AppData\\Local\\FiveM\\FiveM.app\\CitizenFX.ini",
  gta_path: "D:\\SteamLibrary\\steamapps\\common\\Grand Theft Auto V",
  gta_path_valid: true,
  gta_path_cl2: null,
  gta_path_cl2_valid: false,
  builds: [2802, 3095, 3258],
  default_build: 3258,
  update_channel: "production",
  pure_level: null,
};

function detected(p: FiveMPaths, k: PathKey): { value: string | null; valid: boolean } {
  switch (k) {
    case "fivem_app":
      return { value: p.fivem_app, valid: p.fivem_exe_exists };
    case "citizenfx_dir":
      return { value: p.citizenfx_dir, valid: true };
    case "gta_path":
      return { value: p.gta_path ?? null, valid: p.gta_path_valid };
    case "gta_path_cl2":
      return { value: p.gta_path_cl2 ?? null, valid: p.gta_path_cl2_valid };
  }
}

function GamePaths() {
  const { t } = useTranslation();
  const errText = useErrorText();
  const qc = useQueryClient();
  const app = useSection<AppSection>("app", APP_DEFAULTS);
  const status = useQuery({
    queryKey: ["settings", "core-status"],
    queryFn: async () => (hasBackend() ? core.coreStatus() : null),
    staleTime: 10_000,
  });
  const [busy, setBusy] = useState<PathKey | null>(null);
  const paths = hasBackend() ? (status.data?.paths ?? null) : MOCK_PATHS;
  const overrides = app.data?.paths ?? {};

  const apply = async (k: PathKey, value: string | null) => {
    setBusy(k);
    try {
      if (!hasBackend()) return;
      const saved = await app.save({ paths: { ...overrides, [k]: value } }, true);
      if (!saved) return;
      await core.corePathsRediscover();
      toast({ tone: "ok", title: t("settings.paths.saved") });
    } catch (e) {
      toast({ tone: "danger", title: t("settings.paths.invalid"), description: errText(e) });
    } finally {
      setBusy(null);
      // Everything reads paths through core: refresh every view.
      void qc.invalidateQueries();
    }
  };

  const browse = async (k: PathKey) => {
    if (!hasBackend()) return;
    const { open } = await import("@tauri-apps/plugin-dialog");
    const picked = await open({ directory: true, title: t(`settings.paths.key.${k}`), defaultPath: overrides[k] ?? paths?.[k as keyof FiveMPaths]?.toString() ?? undefined });
    if (typeof picked === "string") await apply(k, picked);
  };

  if (hasBackend() && status.isLoading) {
    return (
      <div className="flex flex-col gap-3 py-2">
        {PATH_KEYS.map((k) => (
          <Skeleton key={k} className="h-20 w-full" />
        ))}
      </div>
    );
  }

  return (
    <div className="flex flex-col" data-testid="settings-paths">
      {status.data?.paths_error && (
        <div className="mb-2 rounded-md border border-danger/40 bg-danger/5 px-4 py-3 text-small text-text">
          {t("settings.paths.notFound")} <span className="text-text-3">{errText(status.data.paths_error)}</span>
        </div>
      )}
      {PATH_KEYS.map((k) => {
        const d = paths ? detected(paths, k) : { value: null, valid: false };
        const custom = !!overrides[k];
        return (
          <div key={k} className="flex items-center gap-5 border-b border-line py-5 first:pt-2 last:border-b-0" data-testid={`settings-path-${k}`}>
            <div className="flex min-w-0 flex-1 flex-col gap-1.5">
              <div className="flex items-center gap-2">
                <h3 className="text-body font-semibold text-text">{t(`settings.paths.key.${k}`)}</h3>
                <Tag tone={custom ? "blue" : "neutral"} className="h-5">
                  {custom ? t("settings.paths.custom") : t("settings.paths.auto")}
                </Tag>
                {d.value && (
                  <StatusPill tone={d.valid ? "ok" : "danger"}>{d.valid ? t("settings.paths.valid") : t("settings.paths.broken")}</StatusPill>
                )}
              </div>
              <p className="truncate font-mono text-small text-text-2 rtl:text-right" dir="ltr" title={d.value ?? undefined}>
                {d.value ?? t("settings.paths.none")}
              </p>
              <p className="text-micro text-text-3">{t(`settings.paths.line.${k}`)}</p>
            </div>
            <div className="flex shrink-0 items-center gap-2">
              {custom && (
                <Button size="sm" variant="ghost" icon={<RotateCcw />} disabled={busy !== null} onClick={() => void apply(k, null)}>
                  {t("settings.paths.reset")}
                </Button>
              )}
              <Button size="sm" variant="secondary" icon={<FolderOpen />} disabled={busy !== null || !hasBackend()} onClick={() => void browse(k)}>
                {busy === k ? t("settings.paths.checking") : t("settings.paths.browse")}
              </Button>
            </div>
          </div>
        );
      })}
      {paths && (
        <div className="mt-2 flex flex-wrap items-center gap-2 border-t border-line pt-5">
          <SectionLabel className="me-2">{t("settings.paths.install")}</SectionLabel>
          {paths.default_build != null && <Tag mono>{t("settings.paths.build", { build: paths.default_build })}</Tag>}
          {paths.builds.length > 0 && <Tag mono>{t("settings.paths.builds", { builds: paths.builds.join(" · ") })}</Tag>}
          {paths.update_channel && <Tag mono>{paths.update_channel}</Tag>}
          {paths.pure_level != null && <Tag mono>{t("settings.paths.pure", { level: paths.pure_level })}</Tag>}
        </div>
      )}
    </div>
  );
}

/* ---------------------------------------------------------------- cache */

/** Folder name (not UI text): `cache::PROTECTED` in l911-repair. */
const PROTECTED_FOLDER = "game-storage";

function Cache() {
  const { t, i18n } = useTranslation();
  const lang = i18n.language === "ar" ? "ar" : "en";
  const navigate = useNavigate();
  const info = useCacheInfo(true);
  const repair = useSection<RepairSection>("repair", REPAIR_DEFAULTS);
  const s = repair.data;
  const d = info.data;
  const clean = (fix: string) => void navigate({ to: "/repair", search: { fix } as never });
  const size = (n: number | undefined) => (n == null ? null : formatBytes(n, lang));
  const sizes: Array<{ id: string; label: string; value: string | null; fix?: string }> = [
    { id: "light", label: t("settings.cache.light"), value: size(d?.light_bytes), fix: "repair.cache_clean_light" },
    { id: "full", label: t("settings.cache.full"), value: size(d?.full_bytes), fix: "repair.cache_clean_full" },
  ];

  return (
    <>
      <Row title={t("settings.cache.now")} line={t("settings.cache.nowLine")}>
        <div className="grid grid-cols-3 gap-3" data-testid="settings-cache-sizes">
          {sizes.map((x) => (
            <div key={x.id} className="glass flex flex-col gap-3 rounded-md p-4">
              <span className="text-small text-text-2">{x.label}</span>
              {x.value == null ? <Skeleton className="h-7 w-20" /> : <span className="font-mono text-h2 font-medium tnum text-text">{x.value}</span>}
              <Button size="sm" variant="secondary" className="self-start" onClick={() => clean(x.fix!)}>
                {t("settings.cache.clean")}
              </Button>
            </div>
          ))}
          <div className="flex flex-col gap-3 rounded-md border border-line p-4">
            <span className="flex items-center gap-1.5 text-small text-text-2 [&>svg]:size-3.5">
              <Lock />
              <span className="font-mono" dir="ltr">
                {PROTECTED_FOLDER}
              </span>
            </span>
            {d ? <span className="font-mono text-h2 font-medium tnum text-text-3">{size(d.protected_bytes)}</span> : <Skeleton className="h-7 w-20" />}
            <span className="text-micro text-text-3">{t("settings.cache.protected")}</span>
          </div>
        </div>
      </Row>
      {s ? (
        <>
          <SliderRow
            title={t("settings.cache.limit")}
            line={t("settings.cache.limitLine")}
            value={s.cache_limit_mb}
            display={formatBytes(s.cache_limit_mb * 1024 * 1024, lang)}
            min={512}
            max={8192}
            step={256}
            onChange={(v) => void repair.save({ cache_limit_mb: v })}
          />
          <SliderRow
            title={t("settings.cache.fullLimit")}
            line={t("settings.cache.fullLimitLine")}
            value={s.full_cache_limit_gb}
            display={formatBytes(s.full_cache_limit_gb * 1024 ** 3, lang)}
            min={5}
            max={100}
            step={5}
            onChange={(v) => void repair.save({ full_cache_limit_gb: v })}
          />
          <InlineRow title={t("settings.cache.auto")} line={t("settings.cache.autoLine")} testId="settings-cache-auto">
            <Toggle checked={s.preflight_auto_clean} onCheckedChange={(v) => void repair.save({ preflight_auto_clean: v })} label={t("settings.cache.auto")} />
          </InlineRow>
          <InlineRow title={t("settings.cache.scan")} line={t("settings.cache.scanLine")}>
            <Toggle checked={s.scan_on_start} onCheckedChange={(v) => void repair.save({ scan_on_start: v })} label={t("settings.cache.scan")} />
          </InlineRow>
        </>
      ) : (
        <Skeleton className="mt-4 h-40 w-full" />
      )}
    </>
  );
}

/* ---------------------------------------------------------------- sounds */

function Sounds() {
  const { t, i18n } = useTranslation();
  const sounds = usePrefs((s) => s.sounds);
  const setSounds = usePrefs((s) => s.setSounds);
  return (
    <>
      <InlineRow title={t("settings.sounds.enabled")} line={t("settings.sounds.enabledLine")} testId="settings-sounds-enabled">
        <Toggle checked={sounds.enabled} onCheckedChange={(enabled) => setSounds({ enabled })} label={t("settings.sounds.enabled")} />
      </InlineRow>
      <SliderRow
        title={t("settings.sounds.volume")}
        value={sounds.volume}
        display={`${sounds.volume.toLocaleString(i18n.language === "ar" ? "ar-u-nu-latn" : "en")}%`}
        min={0}
        max={100}
        step={5}
        onChange={(volume) => setSounds({ volume })}
        disabled={!sounds.enabled}
      />
      <div className={cn(!sounds.enabled && "pointer-events-none opacity-40")}>
        {SOUND_EVENTS.map((e) => (
          <InlineRow key={e} title={t(`settings.sounds.event.${e}.title`)} line={t(`settings.sounds.event.${e}.line`)} testId={`settings-sound-${e}`}>
            <Button size="sm" variant="ghost" icon={<Play />} onClick={() => playCue(e, sounds.volume)}>
              {t("settings.sounds.test")}
            </Button>
            <Toggle checked={sounds.events[e]} onCheckedChange={(v) => setSounds({ events: { [e]: v } })} label={t(`settings.sounds.event.${e}.title`)} />
          </InlineRow>
        ))}
      </div>
    </>
  );
}

/* ---------------------------------------------------------------- updates */

function Updates() {
  const { t } = useTranslation();
  const auto = usePrefs((s) => s.autoUpdateCheck);
  const setAuto = usePrefs((s) => s.setAutoUpdateCheck);
  const { data } = useAppInfo();
  const b = data?.build;
  return (
    <>
      <Row title={t("settings.updates.title")} line={t("settings.updates.line")}>
        <UpdatePanel />
      </Row>
      <InlineRow title={t("settings.updates.auto")} line={t("settings.updates.autoLine")} testId="settings-updates-auto">
        <Toggle checked={auto} onCheckedChange={setAuto} label={t("settings.updates.auto")} />
      </InlineRow>
      <InlineRow title={t("settings.updates.installed")} line={t("settings.updates.installedLine")}>
        {b ? (
          <>
            <span className="font-mono text-h2 font-medium tnum text-text">{`v${b.version}`}</span>
            <Tag tone={b.variant === "full" ? "neutral" : "blue"}>{t(`about.build.variant.${b.variant}`)}</Tag>
          </>
        ) : (
          <Skeleton className="h-7 w-32" />
        )}
      </InlineRow>
    </>
  );
}

/* ---------------------------------------------------------------- page */

export function SettingsPage() {
  const { t } = useTranslation();
  const { entry } = useSelectedServer();
  const [section, setSection] = useState<SectionKey>("general");

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <PageHeader
        icon={<Settings />}
        title={t("nav.settings")}
        description={t("pages.settings.description")}
        art={entry ? { seed: entry.server.key, color: entry.color, bannerUrl: entry.server.banner_url } : null}
      />
      <div className="flex min-h-0 flex-1 gap-6 px-10 pt-6 pb-8">
        <nav className="flex w-56 shrink-0 flex-col gap-1">
          <SectionLabel className="px-3 pb-2">{t("settings.sections")}</SectionLabel>
          {SECTIONS.map((s) => (
            <button
              key={s.id}
              type="button"
              onClick={() => setSection(s.id)}
              aria-current={section === s.id ? "page" : undefined}
              data-testid={`settings-nav-${s.id}`}
              className={cn(
                "relative flex h-10 cursor-pointer items-center gap-3 rounded-md px-3 text-body",
                "transition-colors duration-(--dur-fast) ease-launch",
                section === s.id ? "bg-hover text-text" : "text-text-2 hover:bg-hover hover:text-text",
              )}
            >
              {section === s.id && <span className="absolute inset-y-2 start-0 w-0.5 rounded-full bg-accent" />}
              <s.icon size={18} strokeWidth={1.75} />
              <span className="flex-1 text-start">{t(`settings.section.${s.id}`)}</span>
            </button>
          ))}
        </nav>
        <Panel className="min-w-0 flex-1 overflow-y-auto px-8 py-4" data-testid={`settings-${section}`}>
          {section === "general" && <General />}
          {section === "appearance" && <Appearance />}
          {section === "paths" && <GamePaths />}
          {section === "cache" && <Cache />}
          {section === "sounds" && <Sounds />}
          {section === "updates" && <Updates />}
        </Panel>
      </div>
    </div>
  );
}

