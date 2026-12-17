// Browser mock of the mods section (pnpm dev / screenshots). Same shapes as the Rust side; the
// install walks the same 10 steps with timed progress events. Schemas and presets are the real files.
import presetsFile from "../../../../rules/mods_graphics_presets.json";
import timecycleSchema from "../../../../schemas/timecycle.json";
import vsSchema from "../../../../schemas/visualsettings.json";
import weaponsSchema from "../../../../schemas/weapons.json";
import weatherSchema from "../../../../schemas/weather.json";
import type { DropEvent, ModsApi } from "./api";
import { boxesGlb, bytesToBase64 } from "./glb";
import type {
  Category,
  Conflict,
  GraphicsValue,
  ModInfo,
  ModKind,
  ModsSettings,
  Plan,
  Preset,
  Profile,
  Progress,
  PureCompat,
  StagingInfo,
  WeaponInfo,
} from "./ipc.gen";

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const DAY = 86_400_000;
const now = Date.now();

const compatOf = (c: Category): PureCompat => ({ level0: true, level1: c === "audio" || c === "graphics", level2: false });

function mod(id: string, name: string, kind: ModKind, category: Category, extra: Partial<ModInfo> = {}): ModInfo {
  return {
    id,
    name,
    version: "1.0",
    author: null,
    kind,
    category,
    source_hash: id.padEnd(64, "0"),
    installed_at: now - 3 * DAY,
    enabled: true,
    load_order: 0,
    backup_id: `bk-${id}`,
    targets: 4,
    warnings: [],
    temp_disabled: false,
    preview: null,
    compat: compatOf(category),
    conflicts: 0,
    ...extra,
  };
}

function initialMods(): ModInfo[] {
  const list = [
    mod("m01", "Crown Victoria Interceptor", "loose_asset", "models", { version: "2.1", author: "Sgt. Reyes", targets: 6, conflicts: 1, installed_at: now - 2 * DAY }),
    mod("m02", "Lightbar sirens audio", "oiv", "audio", { version: "1.4", author: "WailYelp", targets: 3, installed_at: now - 9 * DAY }),
    mod("m03", "Night streetlights", "visual_data", "graphics", { targets: 5, conflicts: 1, installed_at: now - 1 * DAY, author: "911 community" }),
    mod("m04", "Pursuit handling", "oiv", "gameplay_data", { version: "0.9", targets: 2, enabled: false, installed_at: now - 20 * DAY }),
    mod("m05", "Unmarked Explorer", "rpf", "models", { version: "3.0", author: "Dept. Garage", targets: 1, conflicts: 1, installed_at: now - 6 * 3600_000 }),
    mod("m06", "Dispatch HUD", "plugin", "plugin", { targets: 1, enabled: false, warnings: [{ code: "plugin", severity: "danger", file: "DispatchHUD.asi" }], installed_at: now - 30 * DAY }),
    mod("preset-siren_glow", "Siren glow", "graphics_preset", "graphics", { version: null, targets: 3, installed_at: now - 4 * DAY }),
  ];
  return list.map((m, i) => ({ ...m, load_order: list.length - i }));
}

function initialConflicts(): Conflict[] {
  return [
    {
      target: "rpf:mods/x64e.rpf|levels/gta5/vehicles/police.yft",
      target_kind: "rpf_entry",
      display: "mods\\x64e.rpf › levels/gta5/vehicles/police.yft",
      mods: [
        { mod_id: "m05", name: "Unmarked Explorer", load_order: 3, enabled: true, value: "#9f2c41aa" },
        { mod_id: "m01", name: "Crown Victoria Interceptor", load_order: 7, enabled: true, value: "#5d01e7c2" },
      ],
      winner: "m01",
      picked: false,
      same: false,
      mergeable: false,
    },
    {
      target: "val:app/citizen/common/data/visualsettings.dat|car.sirenlight.night.emissive.on",
      target_kind: "xml_value",
      display: "visualsettings.dat › car.sirenlight.night.emissive.on",
      mods: [
        { mod_id: "preset-siren_glow", name: "Siren glow", load_order: 1, enabled: true, value: "202.5" },
        { mod_id: "m03", name: "Night streetlights", load_order: 5, enabled: true, value: "180.0" },
      ],
      winner: "preset-siren_glow",
      picked: true,
      same: false,
      mergeable: true,
    },
  ];
}

function builtinProfiles(): Profile[] {
  const x = (key: string, value: string) => ({ key, value });
  return [
    {
      id: "performance", name: "Performance", kind: "Performance", mods: [], builtin: true, keep_mods: true, active: false, screenshots: [], source: null,
      settings_overrides: [x("graphics/ShadowQuality", "1"), x("graphics/ReflectionQuality", "0"), x("graphics/GrassQuality", "0"), x("graphics/PostFX", "1"), x("graphics/MSAA", "0"), x("graphics/LodScale", "0.700000")],
      visual_overrides: [],
    },
    { id: "balanced", name: "Balanced", kind: "Play", mods: [], builtin: true, keep_mods: true, active: true, screenshots: [], source: null, settings_overrides: [], visual_overrides: [] },
    {
      id: "cinematic", name: "Cinematic", kind: "Photo", mods: [], builtin: true, keep_mods: true, active: false, screenshots: [], source: null,
      settings_overrides: [x("graphics/PostFX", "3"), x("graphics/DoF", "true"), x("graphics/MotionBlurStrength", "0.200000")],
      visual_overrides: [x("distantlights.size", "0.88"), x("distantlights.streetlight.HDRIntensity", "2.4")],
    },
    {
      id: "auto", name: "Auto", kind: "Performance", mods: [], builtin: true, keep_mods: true, active: false, screenshots: [], source: "perf_auto",
      settings_overrides: [x("graphics/TextureQuality", "1"), x("graphics/LodScale", "0.650000"), x("graphics/ShadowQuality", "1")],
      visual_overrides: [],
    },
  ];
}

const pistolGlb = () =>
  bytesToBase64(
    boxesGlb([
      { c: [0, 0.06, 0], s: [0.22, 0.045, 0.034] },
      { c: [0.012, 0.03, 0], s: [0.19, 0.022, 0.03] },
      { c: [-0.07, -0.03, 0], s: [0.045, 0.11, 0.032] },
      { c: [-0.02, 0.0, 0], s: [0.05, 0.012, 0.012] },
      { c: [0.13, 0.062, 0], s: [0.04, 0.02, 0.02] },
    ]),
  );

function weaponsData(): WeaponInfo[] {
  const stat = (key: string, base: string, edited: string | null = null) => {
    const d = weaponsSchema.stats.find((s) => s.key === key)!;
    return { key, base, edited, min: d.min, max: d.max };
  };
  const w = (name: string, model: string, group: string, stats: ReturnType<typeof stat>[]): WeaponInfo => ({ name, model, group, damage_type: "BULLET", audio: null, stats });
  return [
    w("WEAPON_PISTOL", "w_pi_pistol", "GROUP_PISTOL", [stat("Damage", "26.000000", "30"), stat("ClipSize", "12"), stat("TimeBetweenShots", "0.150000"), stat("AccuracySpread", "1.500000"), stat("HeadShotDamageModifierPlayer", "2.000000"), stat("Force", "40.000000"), stat("Penetration", "0.100000"), stat("WeaponRange", "120.000000"), stat("AnimReloadRate", "1.000000"), stat("NetworkPlayerDamageModifier", "1.000000")]),
    w("WEAPON_COMBATPISTOL", "w_pi_combatpistol", "GROUP_PISTOL", [stat("Damage", "27.000000"), stat("ClipSize", "12"), stat("TimeBetweenShots", "0.120000"), stat("AccuracySpread", "1.000000"), stat("WeaponRange", "120.000000")]),
    w("WEAPON_STUNGUN", "w_pi_stungun", "GROUP_STUNGUN", [stat("Damage", "1.000000"), stat("ClipSize", "1"), stat("WeaponRange", "12.000000")]),
    w("WEAPON_PUMPSHOTGUN", "w_sg_pumpshotgun", "GROUP_SHOTGUN", [stat("Damage", "29.000000"), stat("ClipSize", "8"), stat("TimeBetweenShots", "1.000000"), stat("WeaponRange", "40.000000")]),
    w("WEAPON_CARBINERIFLE", "w_ar_carbinerifle", "GROUP_RIFLE", [stat("Damage", "32.000000"), stat("ClipSize", "30"), stat("TimeBetweenShots", "0.133000"), stat("AccuracySpread", "2.000000"), stat("WeaponRange", "500.000000")]),
    w("WEAPON_SMG", "w_sb_smg", "GROUP_SMG", [stat("Damage", "22.000000"), stat("ClipSize", "30"), stat("TimeBetweenShots", "0.070000"), stat("WeaponRange", "120.000000")]),
    w("WEAPON_NIGHTSTICK", "w_me_nightstick", "GROUP_MELEE", [stat("Damage", "35.000000"), stat("Force", "30.000000")]),
    w("WEAPON_FLASHLIGHT", "w_me_flashlight", "GROUP_MELEE", [stat("Damage", "30.000000")]),
  ];
}

/** Game values for the graphics docs, from the schemas (timecycle: a gentle day curve per param). */
function graphicsValues(file: string, edits: Map<string, string>): GraphicsValue[] {
  const v = (key: string, base: string): GraphicsValue => {
    const e = edits.get(`${file}|${key}`) ?? null;
    return { key, base, current: e ?? base, edited: e };
  };
  if (file === "visualsettings") return vsSchema.keys.map((k) => v(k.key, String((k as { default?: number }).default ?? 1)));
  if (file === "weather") {
    const base: Record<string, number> = { Sun: 1, Cloud: 0.2, WindMin: 0.1, WindMax: 0.6, Rain: 0, Snow: 0, SnowMist: 0, Fog: 0.1 };
    return weatherSchema.weathers.flatMap((w) =>
      weatherSchema.params.map((p) => v(`${w}/${p.key}`, (base[p.key] ?? (w === "RAIN" && p.key === "Rain" ? 0.7 : 0.5)).toFixed(6))),
    );
  }
  return timecycleSchema.params.flatMap((p, i) =>
    ["GLOBAL", "URBAN"].map((r) => {
      const amp = 0.4 + ((i * 37) % 100) / 60;
      const cols = Array.from({ length: 13 }, (_, c) => (amp * (0.35 + 0.65 * Math.sin((Math.PI * c) / 12) ** 2)).toFixed(4));
      return v(`${r}/${p.key}`, " " + cols.join(" "));
    }),
  );
}

export function createMockMods(): ModsApi {
  let mods = initialMods();
  let conflicts = initialConflicts();
  let userProfiles: Profile[] = [
    { id: "p-photo", name: "Patrol photo", kind: "Photo", mods: ["m01", "m03", "preset-siren_glow"], builtin: false, keep_mods: false, active: false, screenshots: [], source: null, settings_overrides: [], visual_overrides: [] },
  ];
  let activeProfile = "balanced";
  let settings: ModsSettings = { private_servers: ["cfx.re/join/abc123"], active_profile: "balanced", server_profiles: {}, max_unpacked_gb: 20 };
  const edits = new Map<string, string>();
  const applied = new Set<string>(["siren_glow"]);
  const progress = new Set<(p: Progress) => void>();
  const changed = new Set<() => void>();
  const drops = new Set<(e: DropEvent) => void>();
  const staged = new Map<string, StagingInfo>();
  const weapons = weaponsData();
  const emit = (p: Progress) => progress.forEach((f) => f(p));
  const touch = () => changed.forEach((f) => f());
  const list = () => [...mods].sort((a, b) => b.load_order - a.load_order).map((m) => ({ ...m }));
  const byId = (id: string) => {
    const m = mods.find((x) => x.id === id);
    if (!m) throw { code: "mods.not_found", detail: id };
    return m;
  };

  // HTML5 drag & drop in the browser (names only).
  if (typeof window !== "undefined") {
    window.addEventListener("dragover", (e) => {
      e.preventDefault();
      drops.forEach((f) => f({ type: "over" }));
    });
    window.addEventListener("dragleave", (e) => {
      if (e.relatedTarget == null) drops.forEach((f) => f({ type: "leave" }));
    });
    window.addEventListener("drop", (e) => {
      e.preventDefault();
      const paths = [...(e.dataTransfer?.files ?? [])].map((f) => f.name);
      drops.forEach((f) => f({ type: "drop", paths }));
    });
  }

  const planFor = (s: StagingInfo): Plan => {
    const isOiv = s.kind === "oiv";
    return {
      staging_id: s.staging_id,
      name: s.name,
      version: s.version ?? null,
      kind: s.kind,
      category: isOiv ? "gameplay_data" : "models",
      ops: [
        { target: "rpf:mods/update/update.rpf|common/data/handling.meta", target_kind: "rpf_entry", display: "mods\\update\\update.rpf › common/data/handling.meta", source: "content/handling.meta", change: "replace", category: "gameplay_data", conflicts_with: ["Pursuit handling"] },
        { target: "rpf:mods/update/update.rpf|common/data/carcols.meta", target_kind: "rpf_entry", display: "mods\\update\\update.rpf › common/data/carcols.meta", source: "_gen/carcols.xml", change: "replace", category: "gameplay_data", conflicts_with: [] },
        { target: "rpf:mods/x64e.rpf|levels/gta5/vehicles/police3.yft", target_kind: "rpf_entry", display: "mods\\x64e.rpf › levels/gta5/vehicles/police3.yft", source: "police3.yft", change: "replace", category: "models", conflicts_with: [] },
        { target: "rpf:mods/x64e.rpf|levels/gta5/vehicles/police3.ytd", target_kind: "rpf_entry", display: "mods\\x64e.rpf › levels/gta5/vehicles/police3.ytd", source: "police3.ytd", change: "replace", category: "models", conflicts_with: [] },
        { target: "rpf:mods/update/update.rpf|common/data/old_lights.meta", target_kind: "rpf_entry", display: "mods\\update\\update.rpf › common/data/old_lights.meta", source: null, change: "delete", category: "gameplay_data", conflicts_with: [] },
      ],
      warnings: isOiv ? [{ code: "oiv_op_unsupported", severity: "warn", file: "readme.txt", detail: "text" }] : [],
      needs_target: [],
      needs_consent: false,
      archives_to_copy: ["mods/update/update.rpf"],
      compat: compatOf(isOiv ? "gameplay_data" : "models"),
      new_files: 0,
      replaced: 4,
      merged: 0,
      deleted: 1,
      blocked: false,
    };
  };

  return {
    status: async () => ({
      fivem_found: true,
      gta_found: true,
      sidecar: true,
      game_running: false,
      mods_dir: "C:\\Users\\me\\AppData\\Local\\FiveM\\FiveM.app\\mods",
      installed: mods.length,
      enabled: mods.filter((m) => m.enabled).length,
      conflicts: conflicts.filter((c) => !c.same).length,
      active_profile: activeProfile,
      client_pure_level: 0,
    }),
    list: async () => list(),
    files: async (id) => {
      const m = byId(id);
      return Array.from({ length: m.targets }, (_, i) => ({
        target: `rpf:mods/x64e.rpf|levels/gta5/vehicles/${m.id}_${i}.yft`,
        target_kind: "rpf_entry" as const,
        display: `mods\\x64e.rpf › levels/gta5/vehicles/${m.id}_${i}.yft`,
        hash: "ab12cd34".repeat(8),
        op: "put",
      }));
    },
    active: async () => ({ mod_ids: mods.filter((m) => m.enabled).map((m) => m.id), at: Date.now() }),
    import: async (path) => {
      const id = `s${Math.random().toString(16).slice(2, 10)}`;
      const name = path.split(/[\\/]/).pop() ?? path;
      emit({ op_id: id, step: 1, state: "running", detail: name });
      await sleep(350);
      if (/\.(exe|bat|ps1)$/i.test(name)) {
        emit({ op_id: id, step: 3, state: "failed", detail: name });
        throw { code: "mods.rejected", detail: `${name}: executable` };
      }
      emit({ op_id: id, step: 1, state: "ok", detail: "18 files" });
      emit({ op_id: id, step: 2, state: "running" });
      await sleep(450);
      emit({ op_id: id, step: 2, state: "ok" });
      const oiv = /\.oiv$/i.test(name);
      const info: StagingInfo = {
        staging_id: id,
        source_name: name,
        source_hash: "f".repeat(64),
        files: [],
        total_size: 48_211_520,
        detections: [{ kind: oiv ? "oiv" : "loose_asset", confidence: 0.95, files: [] }],
        kind: oiv ? "oiv" : "loose_asset",
        name: oiv ? "Police pack — Code 3 lighting" : name.replace(/\.[^.]+$/, ""),
        version: "2.3",
        author: "Code3 Works",
        warnings: [],
      };
      staged.set(id, info);
      return info;
    },
    plan: async (id) => {
      const s = staged.get(id);
      if (!s) throw { code: "mods.not_found", detail: id };
      emit({ op_id: id, step: 3, state: "ok" });
      await sleep(250);
      emit({ op_id: id, step: 4, state: "ok", detail: "5 ops" });
      return planFor(s);
    },
    install: async (id, opts) => {
      const s = staged.get(id);
      if (!s) throw { code: "mods.not_found", detail: id };
      const modId = `m${Math.random().toString(16).slice(2, 8)}`;
      emit({ op_id: id, mod_id: modId, step: 7, state: "running", detail: "5 targets" });
      await sleep(700);
      emit({ op_id: id, mod_id: modId, step: 8, state: "running" });
      await sleep(900);
      emit({ op_id: id, mod_id: modId, step: 9, state: "ok", detail: "5 writes verified" });
      await sleep(500);
      const m = mod(modId, opts.name || s.name, s.kind, s.kind === "oiv" ? "gameplay_data" : "models", { version: s.version ?? null, author: s.author ?? null, targets: 5, installed_at: Date.now(), load_order: Math.max(0, ...mods.map((x) => x.load_order)) + 1, enabled: !opts.disabled });
      mods = [...mods, m];
      staged.delete(id);
      emit({ op_id: id, mod_id: modId, step: 10, state: "ok" });
      touch();
      return { ...m };
    },
    discard: async (id) => {
      staged.delete(id);
    },
    uninstall: async (id) => {
      byId(id);
      await sleep(300);
      mods = mods.filter((m) => m.id !== id);
      conflicts = conflicts.map((c) => ({ ...c, mods: c.mods.filter((m) => m.mod_id !== id) })).filter((c) => c.mods.length > 1);
      touch();
    },
    toggle: async (id, on) => {
      const m = byId(id);
      await sleep(200);
      m.enabled = on;
      touch();
      return { ...m };
    },
    setLoadOrder: async (ids) => {
      const n = ids.length;
      mods = mods.map((m) => (ids.includes(m.id) ? { ...m, load_order: n - ids.indexOf(m.id) } : m));
      touch();
      return list();
    },
    conflicts: async () => conflicts.map((c) => ({ ...c, mods: [...c.mods] })),
    conflictPick: async (target, modId) => {
      conflicts = conflicts.map((c) => {
        if (c.target !== target) return c;
        const byOrder = [...c.mods].sort((a, b) => b.load_order - a.load_order).find((m) => m.enabled)?.mod_id ?? null;
        return { ...c, picked: modId != null, winner: modId ?? byOrder };
      });
      touch();
      return conflicts;
    },
    compat: async (level, key) => {
      const item = (m: ModInfo, reason: string) => ({ mod_id: m.id, name: m.name, category: m.category, reason, confidence: m.category === "graphics" ? "likely" : "confirmed" });
      const on = mods.filter((m) => m.enabled);
      const ok = (m: ModInfo) => (level === 0 ? true : level === 1 ? m.compat.level1 : false) && !(m.kind === "weapons_edit" && !settings.private_servers?.includes(key ?? ""));
      return { pure_level: level, allowed: on.filter(ok).map((m) => item(m, "ok")), blocked: on.filter((m) => !ok(m)).map((m) => item(m, "pure_level")), conflicts: conflicts.filter((c) => !c.same).length };
    },
    profiles: async () => [...builtinProfiles(), ...userProfiles].map((p) => ({ ...p, active: p.id === activeProfile })),
    profileSave: async (p) => {
      const saved: Profile = { ...p, id: p.id || `p${Math.random().toString(16).slice(2, 8)}`, builtin: false, mods: p.mods?.length || p.keep_mods ? (p.mods ?? []) : mods.filter((m) => m.enabled).map((m) => m.id) };
      userProfiles = [...userProfiles.filter((x) => x.id !== saved.id), saved];
      return saved;
    },
    profileDelete: async (id) => {
      userProfiles = userProfiles.filter((p) => p.id !== id);
      if (activeProfile === id) activeProfile = "balanced";
    },
    profileActivate: async (id) => {
      await sleep(600);
      activeProfile = id;
      const p = [...builtinProfiles(), ...userProfiles].find((x) => x.id === id)!;
      if (!p.keep_mods) mods = mods.map((m) => ({ ...m, enabled: p.mods?.includes(m.id) ?? false }));
      settings = { ...settings, active_profile: id };
      touch();
      return { ...p, active: true };
    },
    profileBind: async (k, p) => {
      const sp = { ...settings.server_profiles };
      if (p) sp[k] = p;
      else delete sp[k];
      settings = { ...settings, server_profiles: sp };
    },
    weapons: async () => ({ available: true, error: null, weapons: weapons.map((w) => ({ ...w, stats: w.stats.map((s) => ({ ...s })) })), private_servers: settings.private_servers ?? [], edits_enabled: true }),
    weaponApply: async (ctx, changes) => {
      if (!ctx.local && !settings.private_servers?.includes(ctx.server_key ?? "")) throw { code: "mods.locked", detail: null };
      await sleep(400);
      for (const c of changes) {
        const s = weapons.find((w) => w.name === c.weapon)?.stats.find((s) => s.key === c.stat);
        if (s) s.edited = c.value ?? null;
      }
      touch();
    },
    weaponPreview: async (weapon) => {
      await sleep(300);
      return { weapon, model: weapons.find((w) => w.name === weapon)?.model ?? "", glb_base64: pistolGlb(), meshes: 1, vertices: 40, triangles: 60 };
    },
    graphicsSchema: async () => ({
      visualsettings: vsSchema as never,
      timecycle: timecycleSchema as never,
      weather: weatherSchema as never,
      presets: (presetsFile.presets as unknown as Preset[]).map((p) => ({ ...p, applied: applied.has(p.id) })),
    }),
    graphicsDoc: async (file) => {
      await sleep(150);
      return { file, available: true, error: null, values: graphicsValues(file.startsWith("timecycle:") ? "timecycle" : file, edits) };
    },
    graphicsApply: async (changes) => {
      await sleep(350);
      for (const c of changes) {
        const f = c.file.startsWith("timecycle:") ? "timecycle" : c.file;
        if (c.value == null) edits.delete(`${f}|${c.key}`);
        else edits.set(`${f}|${c.key}`, c.value);
      }
      touch();
    },
    presetApply: async (id, on) => {
      await sleep(400);
      if (on) applied.add(id);
      else applied.delete(id);
      touch();
    },
    settings: async () => ({ ...settings }),
    saveSettings: async (s) => {
      settings = { ...s };
      return settings;
    },
    onProgress: async (cb) => {
      progress.add(cb);
      return () => progress.delete(cb);
    },
    onChanged: async (cb) => {
      changed.add(cb);
      return () => changed.delete(cb);
    },
    onDrop: async (cb) => {
      drops.add(cb);
      return () => drops.delete(cb);
    },
  };
}
