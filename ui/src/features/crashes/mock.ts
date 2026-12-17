import type {
  Confidence,
  CrashRange,
  CrashReport,
  CrashSummary,
  KbMatch,
  LoadedModule,
  Pattern,
  WinEvent,
} from "./ipc.gen";
import type { CrashSource } from "./source";

/**
 * Synthetic crashes for the browser (Vite dev, screenshots, tests). Nothing here comes
 * from a real dump: servers are the shell's fictional ones, ids and addresses are made up.
 * `localStorage["l911.crashes.mock"]` = `empty` | `nofolder` switches to the empty states.
 */
const HOUR = 3_600_000;
const DAY = 24 * HOUR;

const KB: Record<string, KbMatch> = {
  "gpu-tdr": {
    kb_id: "gpu-tdr",
    cause_key: "crash.gpu_tdr.cause",
    fix_ids: ["sys.update_gpu_driver", "perf.lower_settings"],
    confidence: "confirmed",
    en: {
      title: "Graphics driver stopped responding",
      cause:
        "Windows reset the graphics driver because the GPU stopped answering (TDR). Typical causes: an unstable GPU overclock or undervolt, overheating, or a driver bug. Update or clean-install the driver and remove any GPU overclock.",
    },
    ar: {
      title: "تعريف كرت الشاشة توقف عن الاستجابة",
      cause:
        "ويندوز أعاد تشغيل تعريف كرت الشاشة لأن الكرت توقف عن الرد (TDR). الأسباب المعتادة: كسر سرعة غير مستقر، حرارة عالية، أو خلل في التعريف. حدّث التعريف أو ثبته من جديد وشيل أي كسر سرعة.",
    },
    evidence: [
      { kind: "module", detail: "nvwgf2umx.dll" },
      { kind: "event", detail: "Display 4101 — nvlddmkm" },
    ],
  },
  "system-memory": {
    kb_id: "system-memory",
    cause_key: "crash.system_memory.cause",
    fix_ids: ["sys.pagefile", "perf.close_apps", "perf.lower_textures"],
    confidence: "likely",
    en: {
      title: "Windows was out of memory",
      cause:
        "RAM and the page file were almost full when the game crashed, so memory requests could fail. Close heavy background apps, let Windows manage the page file (at least 16 GB), or lower texture settings.",
    },
    ar: {
      title: "ذاكرة الجهاز كانت خالصة",
      cause:
        "الرامات وملف الصفحات كانوا شبه ممتلئين وقت الكراش، فطلبات الذاكرة ممكن تفشل. سكّر البرامج الثقيلة بالخلفية، وخلي ويندوز يدير ملف الصفحات (16 جيجا على الأقل)، أو نزّل إعدادات التكسشر.",
    },
    evidence: [
      { kind: "memory", detail: "RAM load 97%, commit 30 912 / 32 400 MB" },
      { kind: "null_pointer", detail: "write at 0x48" },
    ],
  },
  "overlay-hook": {
    kb_id: "overlay-hook",
    cause_key: "crash.overlay.cause",
    fix_ids: ["sys.disable_overlays"],
    confidence: "likely",
    en: {
      title: "Crash inside an overlay",
      cause:
        "The crash happened inside an overlay or screen-capture tool that hooks into the game. Turn that overlay off for FiveM (or update it) and try again.",
    },
    ar: {
      title: "كراش داخل أداة overlay",
      cause: "الكراش صار داخل أداة overlay أو تصوير شاشة تدخل على اللعبة. طفّها لـ FiveM (أو حدّثها) وجرب مرة ثانية.",
    },
    evidence: [{ kind: "module", detail: "DiscordHook64.dll" }],
  },
};

interface Spec {
  id: string;
  ago: number;
  code: string;
  name: string;
  module: string;
  category: LoadedModule["category"];
  offset: string;
  access: string | null;
  accessAddress: string | null;
  kb: keyof typeof KB | null;
  confidence: Confidence;
  server: { key: string; name: string } | null;
  events?: WinEvent[];
  log?: boolean;
  ram: number;
}

const BASE_MODULES: LoadedModule[] = [
  { name: "FiveM_b3258_GTAProcess.exe", path_kind: "fivem", category: "game", version: null, base: "0x7ff6a0000000", size: 72_000_000, flag: null },
  { name: "citizen-resources-core.dll", path_kind: "fivem", category: "fivem", version: null, base: "0x7ffa10000000", size: 3_100_000, flag: null },
  { name: "gta-streaming-five.dll", path_kind: "fivem", category: "fivem", version: null, base: "0x7ffa12000000", size: 2_400_000, flag: null },
  { name: "nvwgf2umx.dll", path_kind: "windows", category: "gpu_driver", version: "32.0.15.6094", base: "0x7ffa30000000", size: 41_000_000, flag: null },
  { name: "kernel32.dll", path_kind: "windows", category: "system", version: "10.0.26100.1", base: "0x7ffb00000000", size: 770_000, flag: null },
];

const SPECS: Spec[] = [
  {
    id: "5f0c2a9e-1b7d-4c1e-9a52-6d3f8e2b7a10",
    ago: 2 * HOUR,
    code: "0xC0000005",
    name: "EXCEPTION_ACCESS_VIOLATION_READ",
    module: "nvwgf2umx.dll",
    category: "gpu_driver",
    offset: "0x1a2f40",
    access: "read",
    accessAddress: "0x0000000000000010",
    kb: "gpu-tdr",
    confidence: "confirmed",
    server: { key: "k7nq3x", name: "Nightfall City RP" },
    events: [
      { log: "System", id: 4101, provider: "Display", at: 0, summary: "Display driver nvlddmkm stopped responding and has successfully recovered." },
    ],
    log: true,
    ram: 71,
  },
  ...[1, 3, 6].map(
    (d, i): Spec => ({
      id: `9b2e7c4d-${i}a3f-4e2b-8c1d-3f6a9e0b5c2${i}`,
      ago: d * DAY + 3 * HOUR,
      code: "0xC0000005",
      name: "EXCEPTION_ACCESS_VIOLATION_WRITE",
      module: "FiveM_b3258_GTAProcess.exe",
      category: "game",
      offset: "0x93afd0",
      access: "write",
      accessAddress: "0x0000000000000048",
      kb: i === 0 ? "system-memory" : null,
      confidence: i === 0 ? "likely" : "unknown",
      server: { key: "d2lmr8", name: "Desert Line Roleplay" },
      ram: i === 0 ? 97 : 84,
    }),
  ),
  {
    id: "3c8d1e5f-7a2b-4d9c-b6e0-1f4a7c2d9e83",
    ago: 4 * DAY + 7 * HOUR,
    code: "0xC0000005",
    name: "EXCEPTION_ACCESS_VIOLATION_READ",
    module: "DiscordHook64.dll",
    category: "overlay",
    offset: "0x2b1c0",
    access: "read",
    accessAddress: "0x0000000000000000",
    kb: "overlay-hook",
    confidence: "likely",
    server: { key: "h9pt4c", name: "Harbor Patrol 911" },
    ram: 66,
  },
  {
    id: "7e1a4b9c-2d6f-4a8e-9c3b-5d0f2e7a1b46",
    ago: 9 * DAY + 5 * HOUR,
    code: "0xC0000005",
    name: "EXCEPTION_ACCESS_VIOLATION_WRITE",
    module: "gta-streaming-five.dll",
    category: "fivem",
    offset: "0x20f0f",
    access: "write",
    accessAddress: "0x000000000000001c",
    kb: null,
    confidence: "unknown",
    server: null,
    ram: 79,
  },
];

const LOG_TAIL = [
  "[    412031] [b3258_GTAProcess]  MainThrd/ Loading streaming assets…",
  "[    412890] [b3258_GTAProcess]  MainThrd/ Mounted 3812 packfiles",
  "[    413204] [    CitizenFX.exe]  CrashThrd/ Process crash captured. Crash dialog content:",
  "[    413205] [    CitizenFX.exe]  CrashThrd/ nvwgf2umx.dll+1A2F40",
];

function short(id: string) {
  let h = 0;
  for (const c of id) h = (Math.imul(h, 31) + c.charCodeAt(0)) | 0;
  return (h >>> 0).toString(16).padStart(8, "0");
}

function signature(s: Spec) {
  const off = (parseInt(s.offset, 16) & ~0xf).toString(16);
  return `${s.code.toLowerCase()}|${s.module.toLowerCase()}|0x${off}|3258`;
}

function build(now: number): { summaries: CrashSummary[]; reports: Map<string, CrashReport> } {
  const reports = new Map<string, CrashReport>();
  const summaries = SPECS.map((s): CrashSummary => {
    const at = now - s.ago;
    const kb = s.kb ? KB[s.kb] : null;
    const sig = signature(s);
    const raw = `${s.name} in ${s.module}+${s.offset}`;
    const same = SPECS.filter((o) => o !== s && signature(o) === sig).length;
    const modules: LoadedModule[] = BASE_MODULES.some((m) => m.name === s.module)
      ? BASE_MODULES
      : [...BASE_MODULES, { name: s.module, path_kind: "user_profile", category: s.category, version: "1.0.9015", base: "0x7ffa50000000", size: 1_900_000, flag: "Discord overlay" }];
    reports.set(s.id, {
      id: s.id,
      at,
      dump_file: `${s.id}.dmp`,
      dump_size: 9_400_000,
      dump_exists: s.ago < 7 * DAY,
      signature: sig,
      short_signature: short(sig),
      confidence: s.confidence,
      summary: kb?.en.title ?? raw,
      primary: kb ? { ...kb, confidence: s.confidence } : null,
      also: s.kb === "gpu-tdr" ? [{ ...KB["system-memory"], confidence: "likely", evidence: [KB["system-memory"].evidence[0]] }] : [],
      dump: {
        exception_code: s.code,
        exception_name: s.name,
        exception_address: "0x7ffa301a2f40",
        access: s.access,
        access_address: s.accessAddress,
        module: s.module,
        module_category: s.category,
        offset: s.offset,
        crashing_thread: 7412,
        stack: [
          { module: s.module, offset: s.offset, trust: "context" },
          { module: s.module, offset: "0x1a20b8", trust: "scan" },
          { module: "gta-streaming-five.dll", offset: "0x3c41e", trust: "scan" },
          { module: "kernel32.dll", offset: "0x17374", trust: "scan" },
        ],
        modules,
        unloaded_modules: [],
        assertion: null,
        os: "Windows 10.0.26100",
        cpu_count: 16,
        threads: 286,
        process_uptime_s: 1934,
      },
      dump_error: null,
      fivem: {
        signature: `${s.category === "game" ? "GTA5_b3258.exe" : s.module.toLowerCase()}+${s.offset.slice(2).toUpperCase()}`,
        name: "comet-social-timing",
        known_explanation: null,
        game_state: "Game Running",
        build: 3258,
        packs_used: 3812,
        packs_max: 4189,
        has_gamelog: true,
        gpu: "NVIDIA GeForce RTX 3070",
      },
      memory: {
        ram_total_mb: 16_120,
        ram_available_mb: Math.round(16_120 * (1 - s.ram / 100)),
        memory_load_pct: s.ram,
        commit_used_mb: Math.round(32_400 * (s.ram / 100)),
        commit_limit_mb: 32_400,
        pagefile_total_mb: 16_384,
        pagefile_free_mb: 2_210,
        process_private_mb: 7_830,
        process_working_set_mb: 5_120,
        process_virtual_mb: 48_000,
        streaming_oom: false,
        vram_mb: s.server ? 6_910 : null,
      },
      context: s.server
        ? {
            server_key: s.server.key,
            server_name: s.server.name,
            endpoint: null,
            profile_id: "balanced",
            mods: s.kb === "gpu-tdr" ? ["visual-pack", "siren-sounds"] : [],
            vram_mb: 6_910,
            minutes_since_mod_change: s.kb === "gpu-tdr" ? 42 : null,
            source: "live",
          }
        : { server_key: null, server_name: null, endpoint: null, profile_id: null, mods: [], vram_mb: null, minutes_since_mod_change: null, source: "history" },
      events: (s.events ?? []).map((e) => ({ ...e, at: at - 20_000 })),
      log_file: s.log ? "CitizenFX_log_example.log" : null,
      log_tail: s.log ? LOG_TAIL : [],
      patterns: s.server?.key === "d2lmr8" ? PATTERNS : [],
      analyzer_version: 1,
    });
    return {
      id: s.id,
      at,
      signature: sig,
      short_signature: short(sig),
      exception_code: s.code,
      module: s.module,
      offset: s.offset,
      build: 3258,
      fivem_name: "comet-social-timing",
      server_key: s.server?.key ?? null,
      server_name: s.server?.name ?? null,
      kb_id: kb?.kb_id ?? null,
      confidence: s.confidence,
      summary: kb?.en.title ?? raw,
      title_en: kb?.en.title ?? null,
      title_ar: kb?.ar.title ?? null,
      same_signature: same,
    };
  });
  return { summaries, reports };
}

const PATTERNS: Pattern[] = [
  {
    factor: "server",
    value: "d2lmr8",
    label: "Desert Line Roleplay",
    crashes_with: 3,
    sessions_with: 5,
    crashes_without: 2,
    sessions_without: 14,
    rate_with: 0.6,
    rate_without: 0.14,
  },
];

const SINCE: Record<CrashRange, number | null> = { day: DAY, week: 7 * DAY, month: 30 * DAY, quarter: 90 * DAY, all: null };

const mode = () => {
  try {
    return localStorage.getItem("l911.crashes.mock");
  } catch {
    return null;
  }
};

const delay = <T,>(v: T, ms = 220) => new Promise<T>((r) => setTimeout(() => r(v), ms));

export function createMockCrashSource(now = () => Date.now()): CrashSource {
  const data = build(now());
  return {
    status: () =>
      delay({
        watching: mode() !== "nofolder",
        crashes_dir_found: mode() !== "nofolder",
        initial_scan_done: true,
        total: mode() ? 0 : data.summaries.length,
        kb_entries: 15,
        kb_error: null,
      }),
    list: (range) => {
      if (mode()) return delay([]);
      const span = SINCE[range];
      return delay(data.summaries.filter((s) => span == null || (s.at ?? 0) >= now() - span));
    },
    get: (id) => {
      const r = data.reports.get(id);
      return r ? delay(r) : Promise.reject(new Error(`no crash ${id}`));
    },
    reanalyze: (id) => {
      const r = data.reports.get(id);
      return r ? delay(r, 600) : Promise.reject(new Error(`no crash ${id}`));
    },
    patterns: () => delay(mode() ? [] : PATTERNS),
    export: (id, includeDump) =>
      delay({ path: `exports\\crash-${short(id)}-${id.slice(0, 8)}.zip`, bytes: includeDump ? 9_412_000 : 18_400, included_dump: includeDump }, 500),
    revealExport: () => delay(undefined),
    subscribe: () => () => {},
  };
}
