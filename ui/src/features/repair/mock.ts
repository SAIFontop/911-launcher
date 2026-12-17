import type { CacheInfo, CheckCategory, CheckCost, CheckResult, FixOutcome, FixPlan, PlannedChange, RepairStatus, ScanKind, ScanReport, Severity } from "./ipc.gen";
import { FIX_ALL, FIX_ROUTES, SEVERITIES } from "./model";
import type { Progress, RepairSource } from "./source";

/**
 * Synthetic repair data for the browser (Vite dev, screenshots, tests). Nothing here touches or
 * reads a real install: paths, sizes and versions are made up to look like a typical PC.
 * `localStorage["l911.repair.mock"]`: `scanned` = start with a finished scan, `running` = FiveM
 * open, `clean` = start with a clean scan. Default: never scanned (the idle screen).
 */
const MB = 1024 ** 2;
const GB = 1024 ** 3;

interface CheckDef {
  id: string;
  category: CheckCategory;
  cost: CheckCost;
}

const CHECKS: CheckDef[] = [
  { id: "fivem.installed", category: "fivem", cost: "light" },
  { id: "fivem.integrity", category: "fivem", cost: "light" },
  { id: "fivem.ini", category: "fivem", cost: "light" },
  { id: "gta.path", category: "gta", cost: "light" },
  { id: "gta.builds", category: "gta", cost: "light" },
  { id: "config.gta5_settings", category: "config", cost: "light" },
  { id: "config.fivem_cfg", category: "config", cost: "light" },
  { id: "mods.broken", category: "mods", cost: "light" },
  { id: "mods.conflicts", category: "mods", cost: "light" },
  { id: "cache.size", category: "cache", cost: "light" },
  { id: "cache.corrupt", category: "cache", cost: "light" },
  { id: "sys.disk", category: "system", cost: "light" },
  { id: "sys.ram", category: "system", cost: "light" },
  { id: "sys.gpu_driver", category: "system", cost: "light" },
  { id: "sys.vcredist", category: "system", cost: "light" },
  { id: "sys.dotnet10", category: "system", cost: "light" },
  { id: "sys.conflicting_software", category: "system", cost: "light" },
  { id: "net.dns", category: "network", cost: "heavy" },
  { id: "net.cfx", category: "network", cost: "heavy" },
  { id: "net.loss", category: "network", cost: "heavy" },
];

type Fault = "integrity" | "cache" | "settings" | "gpu" | "overlay";

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const mode = () => (typeof localStorage !== "undefined" ? localStorage.getItem("l911.repair.mock") : null);

function result(def: CheckDef, severity: Severity, state: string, params: Record<string, string | number> = {}, evidence: string[] = [], fixes: string[] = []): CheckResult {
  const p: Record<string, string> = {};
  for (const [k, v] of Object.entries(params)) p[k] = String(v);
  return { id: def.id, category: def.category, cost: def.cost, severity, state, params: p, evidence, fixes, duration_ms: 3 + ((def.id.length * 7) % 40) };
}

function runCheck(def: CheckDef, faults: Set<Fault>, kind: ScanKind, running: boolean): CheckResult {
  const app = "C:\\Users\\player\\AppData\\Local\\FiveM\\FiveM.app";
  switch (def.id) {
    case "fivem.installed":
      return result(def, "ok", "ok", { version: "" }, [app]);
    case "fivem.integrity":
      return faults.has("integrity")
        ? result(def, "error", "bad", { count: 2, checked: 419 }, ["citizen\\common\\data\\gameconfig.xml: hash mismatch", "citizen\\platform\\levels\\gta5\\citizen.rpf: missing"], ["repair.restore_fivem_files"])
        : result(def, "ok", kind === "full" ? "ok_hashed" : "ok", { checked: 419 });
    case "fivem.ini":
      return result(def, "ok", "ok", { path: "D:\\Games\\Grand Theft Auto V" });
    case "gta.path":
      return result(def, "ok", "ok", { path: "D:\\Games\\Grand Theft Auto V" });
    case "gta.builds":
      return result(def, "ok", "ok", { count: 14, latest: 3570 });
    case "config.gta5_settings":
      return faults.has("settings")
        ? result(def, "warning", "out_of_range", { count: 2 }, ["Graphics/TextureQuality = 7 → 2", "Graphics/MSAA = 16 → 8"], ["repair.gta5_settings"])
        : result(def, "ok", "ok");
    case "config.fivem_cfg":
      return result(def, "ok", "ok", { lines: 12 });
    case "mods.broken":
      return result(def, "ok", "ok", { count: 6 });
    case "mods.conflicts":
      return result(def, "info", "delegated", {}, [], ["mods.review"]);
    case "cache.size":
      if (faults.has("cache")) return result(def, "warning", "over_limit", { light_mb: 2310, limit_mb: 2048 }, [], ["repair.cache_clean_light"]);
      return kind === "full" ? result(def, "ok", "ok_full", { full_gb: "21.4", light_mb: 164, limit_mb: 2048 }) : result(def, "ok", "ok", { light_mb: 164, limit_mb: 2048 });
    case "cache.corrupt":
      return running ? result(def, "info", "skipped_running") : result(def, "info", "stale_unconfirmed", { count: 20, mb: 34 });
    case "sys.disk":
      return result(def, "ok", "ok", { free_gb: "118.7", drive: "C:" });
    case "sys.ram":
      return result(def, "ok", "ok", { ram_gb: 16, pagefile_gb: 28, managed: "true" });
    case "sys.gpu_driver":
      return faults.has("gpu")
        ? result(def, "warning", "old", { name: "NVIDIA GeForce RTX 4070", version: "31.0.15.3623", date: "2025-06-10", age_days: 556, vendor: "nvidia" }, ["31.0.15.3623 (2025-06-10)"], ["sys.update_gpu_driver"])
        : result(def, "ok", "ok", { name: "NVIDIA GeForce RTX 4070", version: "32.0.16.2147", date: "2026-11-28", age_days: 19, vendor: "nvidia" });
    case "sys.vcredist":
      return result(def, "ok", "ok", { version: "v14.52.37025.00" });
    case "sys.dotnet10":
      return result(def, "ok", "ok", { version: "10.0.10" });
    case "sys.conflicting_software":
      return faults.has("overlay")
        ? result(
            def,
            "info",
            "found",
            {
              count: 1,
              names: "RivaTuner Statistics Server",
              list_en: "RivaTuner Statistics Server: its overlay hooks the game's renderer and is a known crash source.",
              list_ar: "RivaTuner Statistics Server: واجهته تدخل على رسوم اللعبة ومعروفة إنها تسبب كراشات.",
            },
            ['RivaTuner Statistics Server (["RTSS.exe"]) [rtss]'],
            ["sys.disable_overlays"],
          )
        : result(def, "ok", "ok", { rules: 8 });
    case "net.dns":
      return result(def, "ok", "ok", { count: 4, failed: 0 });
    case "net.cfx":
      return result(def, "ok", "ok", { ms: 142, failed: 0, count: 4 });
    case "net.loss":
      return result(def, "ok", "ok", { endpoint: "203.0.113.24:30120", loss: 0, rtt_ms: 48 });
  }
  return result(def, "info", "unknown");
}

const FIX_FAULT: Record<string, Fault> = {
  "repair.restore_fivem_files": "integrity",
  "repair.cache_clean_light": "cache",
  "repair.gta5_settings": "settings",
};

const GUIDE: Record<string, { link: string | null; steps: number }> = {
  "sys.update_gpu_driver": { link: "driver.nvidia", steps: 3 },
  "sys.pagefile": { link: "windows.performance_options", steps: 3 },
  "sys.disable_overlays": { link: null, steps: 3 },
  "sys.cpu_stability": { link: null, steps: 3 },
  "fivem.install": { link: "fivem.download", steps: 2 },
  "fivem.first_start": { link: null, steps: 1 },
  "gta.builds_info": { link: null, steps: 2 },
  "sys.vcredist_install": { link: "vcredist", steps: 2 },
  "sys.dotnet10_install": { link: "dotnet10", steps: 2 },
  "net.check_connection": { link: "cfx.status", steps: 3 },
};

const change = (action: PlannedChange["action"], target: string, extra: Partial<PlannedChange> = {}): PlannedChange => ({ action, target, bytes: null, files: null, note: null, ...extra });

export function createMockRepairSource(): RepairSource {
  const m = mode();
  const running = m === "running";
  const faults = new Set<Fault>(m === "clean" ? [] : ["integrity", "cache", "settings", "gpu", "overlay"]);
  const progress = new Set<(p: Progress) => void>();
  const scanned = new Set<() => void>();
  let lastQuick: ScanReport | null = null;
  let lastFull: ScanReport | null = null;
  let scanning = false;
  let resetBackup: string | null = null;
  let seq = 0x7f3a2c91;
  const tokens = new Map<string, string>();
  const emit = (p: Progress) => progress.forEach((cb) => cb(p));

  const build = (kind: ScanKind): ScanReport => {
    const results = CHECKS.filter((c) => kind === "full" || c.cost === "light").map((c) => runCheck(c, faults, kind, running));
    results.sort((a, b) => SEVERITIES.indexOf(a.severity) - SEVERITIES.indexOf(b.severity));
    const counts = { ok: 0, info: 0, warning: 0, error: 0 };
    for (const r of results) counts[r.severity] += 1;
    const now = Date.now();
    return { kind, started_at: now - 900, finished_at: now, game_running: running, results, counts };
  };

  if (m === "scanned" || m === "clean" || m === "running") lastQuick = build("quick");

  const plan = (fixId: string): FixPlan => {
    const base: FixPlan = {
      fix_id: fixId,
      kind: "run",
      token: null,
      changes: [],
      reversible: false,
      needs_game_closed: true,
      game_running: running,
      can_apply: false,
      blocked: null,
      route: null,
      link: null,
      notes: [],
      total_bytes: 0,
      total_files: 0,
      includes: [],
    };
    if (FIX_ROUTES[fixId]) return { ...base, kind: "route", needs_game_closed: false, route: FIX_ROUTES[fixId], changes: [change("navigate", FIX_ROUTES[fixId])] };
    const g = GUIDE[fixId];
    if (g) {
      const notes = Array.from({ length: g.steps }, (_, i) => `guidance.${fixId}.${i + 1}`);
      return { ...base, kind: "guidance", needs_game_closed: false, link: g.link, notes, changes: g.link ? [change("open", g.link)] : [] };
    }
    let p: FixPlan = base;
    switch (fixId) {
      case "repair.cache_clean_light":
        p = {
          ...base,
          changes: [
            change("delete", "data\\cache", { bytes: 2_310 * MB, files: 412, note: "rebuilds" }),
            change("delete", "data\\server-cache", { bytes: 1_200, files: 3, note: "rebuilds" }),
            change("keep", "data\\game-storage", { note: "never_touched" }),
            change("keep", "data\\cache\\launcher_skip_mtl2", { note: "marker" }),
          ],
          notes: ["plan.note.cache_not_backed_up"],
          total_bytes: 2_310 * MB,
          total_files: 415,
          blocked: faults.has("cache") ? null : "nothing_to_do",
        };
        break;
      case "repair.cache_clean_full":
        p = {
          ...base,
          changes: [
            change("delete", "data\\cache", { bytes: 164 * MB, files: 29, note: "rebuilds" }),
            change("delete", "data\\server-cache-priv", { bytes: 19.1 * GB, files: 9580, note: "rebuilds" }),
            change("delete", "data\\nui-storage", { bytes: 1.8 * GB, files: 1204, note: "nui_local_storage" }),
            change("keep", "data\\game-storage", { note: "never_touched" }),
          ],
          notes: ["plan.note.cache_not_backed_up"],
          total_bytes: 21.1 * GB,
          total_files: 10_813,
        };
        break;
      case "repair.restore_fivem_files":
        p = {
          ...base,
          reversible: true,
          changes: [
            change("backup", "FiveM.app", { files: 2 }),
            change("restore", "citizen\\common\\data\\gameconfig.xml", { bytes: 182_000 }),
            change("restore", "citizen\\platform\\levels\\gta5\\citizen.rpf", { bytes: 41 * MB }),
          ],
          total_bytes: 41 * MB + 182_000,
          total_files: 2,
          blocked: faults.has("integrity") ? null : "nothing_to_do",
        };
        break;
      case "repair.gta5_settings":
        p = {
          ...base,
          reversible: true,
          changes: [
            change("backup", "%APPDATA%\\CitizenFX\\gta5_settings.xml", { files: 1 }),
            change("write", "Graphics/TextureQuality: 7 → 2"),
            change("write", "Graphics/MSAA: 16 → 8"),
          ],
          total_files: 1,
          blocked: faults.has("settings") ? null : "nothing_to_do",
        };
        break;
      case "repair.ini_path":
      case "repair.fivem_cfg":
        p = { ...base, reversible: true, blocked: "nothing_to_do" };
        break;
      case "repair.reset_everything":
        p = {
          ...base,
          reversible: true,
          changes: [
            change("backup", "FiveM.app (without data, logs, crashes) + CitizenFX", { bytes: 812 * MB, files: 1462, note: "pinned" }),
            change("delete", "mods", { bytes: 1.2 * GB, files: 6, note: "mods_removed" }),
            change("delete", "citizen\\common\\data\\visualsettings.dat", { note: "not_shipped" }),
            change("delete", "data (cache, full)", { bytes: 21.3 * GB, note: "rebuilds" }),
            change("keep", "data\\game-storage", { note: "never_touched" }),
          ],
          notes: ["plan.note.reset_undo", "plan.note.cache_not_backed_up"],
          total_bytes: 812 * MB,
          total_files: 1462,
        };
        break;
      case "all": {
        const ids = FIX_ALL.filter((id) => FIX_FAULT[id] && faults.has(FIX_FAULT[id]));
        const parts = ids.map(plan);
        p = {
          ...base,
          reversible: true,
          includes: ids,
          changes: parts.flatMap((x) => x.changes),
          total_bytes: parts.reduce((s, x) => s + x.total_bytes, 0),
          total_files: parts.reduce((s, x) => s + x.total_files, 0),
          blocked: ids.length ? null : "nothing_to_do",
        };
        break;
      }
      default:
        throw { code: "repair.unknown_fix", message_key: "errors.repair.unknown_fix", detail: fixId };
    }
    if (!p.blocked && running) p.blocked = "game_running";
    p.can_apply = !p.blocked;
    return p;
  };

  const applyOne = async (fixId: string): Promise<FixOutcome> => {
    const p = plan(fixId);
    const steps = Math.max(2, Math.min(6, p.changes.length));
    for (let i = 1; i <= steps; i++) {
      await sleep(260);
      emit({ op: fixId === "repair.reset_everything" ? "reset" : "fix", step: fixId, done: i, total: steps });
    }
    const fault = FIX_FAULT[fixId];
    if (fault) faults.delete(fault);
    const backup = p.reversible ? `bk_${(seq++).toString(16)}` : null;
    if (fixId === "repair.reset_everything") resetBackup = backup;
    return {
      fix_id: fixId,
      status: "done",
      route: null,
      link: null,
      backup_id: backup,
      changed_files: p.total_files,
      freed_bytes: fixId.startsWith("repair.cache_clean") ? p.total_bytes : 0,
      errors: [],
      plan: null,
      notes: [],
    };
  };

  return {
    async status(): Promise<RepairStatus> {
      await sleep(60);
      return {
        game_running: running,
        fivem_found: true,
        scanning,
        last_quick: lastQuick,
        last_full: lastFull,
        last_crash: { crash_id: "mock-gpu-tdr", summary: "Graphics driver stopped responding", at: Date.now() - 26 * 3_600_000 },
        reset_backup_id: resetBackup,
      };
    },
    async scan(kind) {
      scanning = true;
      const defs = CHECKS.filter((c) => kind === "full" || c.cost === "light");
      for (let i = 0; i < defs.length; i++) {
        await sleep(kind === "full" ? 220 : 140);
        emit({ op: "scan", step: defs[i].id, done: i + 1, total: defs.length });
      }
      const r = build(kind);
      if (kind === "full") lastFull = r;
      else lastQuick = r;
      scanning = false;
      scanned.forEach((cb) => cb());
      return r;
    },
    async plan(fixId) {
      await sleep(180);
      const p = plan(fixId);
      if (p.kind === "run" && p.can_apply) {
        p.token = `tok-${fixId}-${Date.now()}`;
        tokens.set(fixId, p.token);
      }
      return p;
    },
    async apply(fixId, token) {
      if (!token || tokens.get(fixId) !== token) {
        return [{ fix_id: fixId, status: "needs_confirm", changed_files: 0, freed_bytes: 0, errors: [], notes: [], plan: plan(fixId) }];
      }
      tokens.delete(fixId);
      if (fixId !== "all") return [await applyOne(fixId)];
      const out: FixOutcome[] = [];
      for (const id of plan("all").includes) out.push(await applyOne(id));
      return out;
    },
    async cacheInfo(): Promise<CacheInfo> {
      await sleep(400);
      const light = faults.has("cache") ? 2_310 * MB : 164 * MB;
      const folders = [
        { name: "cache", level: "light" as const, exists: true, bytes: light, files: faults.has("cache") ? 412 : 29 },
        { name: "server-cache", level: "light" as const, exists: true, bytes: 1_200, files: 3 },
        { name: "server-cache-priv", level: "full" as const, exists: true, bytes: 19.1 * GB, files: 9580 },
        { name: "nui-storage", level: "full" as const, exists: true, bytes: 1.8 * GB, files: 1204 },
        { name: "game-storage", level: null, exists: true, bytes: 5.7 * GB, files: 310 },
      ];
      return {
        data_dir: "C:\\Users\\player\\AppData\\Local\\FiveM\\FiveM.app\\data",
        folders,
        light_bytes: light + 1_200,
        full_bytes: light + 1_200 + 20.9 * GB,
        protected_bytes: 5.7 * GB,
        measured_at: Date.now(),
        full_measured: true,
        size_bytes: light + 1_200,
        limit_bytes: 2048 * MB,
        cleanable_bytes: light + 1_200,
      };
    },
    async undo(backupId) {
      await sleep(500);
      if (backupId === resetBackup) resetBackup = null;
      return { fix_id: "undo", status: "done", backup_id: `bk_${(seq++).toString(16)}`, changed_files: 3, freed_bytes: 0, errors: [], notes: [], plan: null, route: null, link: null };
    },
    async openLink() {},
    async modsHealth() {
      return null;
    },
    onProgress(cb) {
      progress.add(cb);
      return () => progress.delete(cb);
    },
    onScanned(cb) {
      scanned.add(cb);
      return () => scanned.delete(cb);
    },
  };
}
