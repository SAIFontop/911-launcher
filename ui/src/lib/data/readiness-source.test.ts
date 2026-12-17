import { beforeEach, describe, expect, it, vi } from "vitest";
import type { CompatReport } from "../../features/mods/ipc.gen";
import type { CacheInfo } from "../../features/repair/ipc.gen";
import type { ServerSummary } from "../models";

/**
 * The real READY source against a fake Tauri: `invoke` answers by command name, `listen` handlers are
 * captured so the test can emit the mods / repair events that make the Mods and Cache lines stale.
 */
const handlers = new Map<string, (e: { payload: unknown }) => void>();
const invoke = vi.fn();

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (name: string, cb: (e: { payload: unknown }) => void) => {
    handlers.set(name, cb);
    return () => handlers.delete(name);
  }),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a), isTauri: () => true }));

const MB = 1024 * 1024;
const item = (name: string, id: string) => ({ mod_id: id, name, category: "Visual", reason: "pure_level", confidence: "confirmed" });
const compat = (blocked: number, conflicts = 0, pure_level = 1): CompatReport =>
  ({ pure_level, allowed: [item("a", "a")], blocked: Array.from({ length: blocked }, (_, i) => item(`b${i}`, `b${i}`)), conflicts }) as CompatReport;
const cache = (size_mb: number, limit_mb: number): CacheInfo =>
  ({ data_dir: "x", folders: [], light_bytes: size_mb * MB, full_bytes: size_mb * MB, protected_bytes: 0, measured_at: 0, full_measured: false, size_bytes: size_mb * MB, limit_bytes: limit_mb * MB, cleanable_bytes: size_mb * MB }) as CacheInfo;

describe("mods and cache readiness items", async () => {
  const { modsItem, cacheItem, formatSize } = await import("./readiness-source");

  it("mods: conflicts = danger, blocked = warn with count and level, else ok", () => {
    expect(modsItem(compat(0), 1)).toMatchObject({ status: "ok", params: { level: 1, count: 0 } });
    expect(modsItem(compat(2, 0, 2), 2)).toMatchObject({ status: "warn", params: { level: 2, count: 2 } });
    expect(modsItem(compat(2, 1), 1)).toMatchObject({ status: "danger" });
    expect(modsItem({ failed: "core.fivem_not_found" }, 1)).toMatchObject({ status: "unknown", reason: "noFiveM", params: { level: 1 } });
    expect(modsItem({ failed: "mods.internal" }, 0)).toMatchObject({ status: "unknown", reason: "error" });
  });

  it("cache: size shown, over the limit = warn, no limit = ok", () => {
    expect(cacheItem(cache(640, 2048))).toMatchObject({ status: "ok", params: { size: "640 MB", limit: "2.0 GB" } });
    expect(cacheItem(cache(3100, 2048))).toMatchObject({ status: "warn", params: { size: "3.0 GB" } });
    expect(cacheItem(cache(3100, 0))).toMatchObject({ status: "ok" });
    expect(cacheItem({ failed: "core.fivem_not_found" })).toMatchObject({ status: "unknown", reason: "noFiveM" });
    expect(formatSize(1000)).toBe("<1 MB");
  });
});

describe("createReadinessSource", () => {
  beforeEach(() => {
    handlers.clear();
    invoke.mockReset();
  });

  const summary = { server: { pure_level: 2, enforce_build: null } } as unknown as ServerSummary;

  it("asks mods with the server's pureLevel and repair for the light cache size", async () => {
    invoke.mockImplementation(async (cmd: string, args: Record<string, unknown>) => {
      if (cmd === "plugin:l911-mods|compat") return compat(Number(args.pureLevel) === 2 ? 1 : 0, 0, Number(args.pureLevel));
      if (cmd === "plugin:l911-repair|cache_info") return cache(900, 2048);
      throw { code: "x.unused" };
    });
    const { createReadinessSource } = await import("./readiness-source");
    const items = await createReadinessSource(async () => summary).check("srv", null);
    expect(invoke).toHaveBeenCalledWith("plugin:l911-mods|compat", { pureLevel: 2, serverKey: "srv" }, undefined);
    expect(invoke).toHaveBeenCalledWith("plugin:l911-repair|cache_info", { full: null }, undefined);
    expect(items.map((i) => [i.id, i.status])).toEqual([
      ["build", "unknown"],
      ["mods", "warn"],
      ["cache", "ok"],
      ["vram", "unknown"],
      ["crashes", "unknown"],
    ]);
  });

  it("falls back to 'not checked' when FiveM is missing", async () => {
    invoke.mockImplementation(async () => {
      throw { code: "core.fivem_not_found", message_key: "errors.core.fivem_not_found" };
    });
    const { createReadinessSource } = await import("./readiness-source");
    const items = await createReadinessSource(async () => null).check("srv", null);
    expect(items.find((i) => i.id === "mods")).toMatchObject({ status: "unknown", reason: "noFiveM", params: { level: 0 } });
    expect(items.find((i) => i.id === "cache")).toMatchObject({ status: "unknown", reason: "noFiveM" });
  });
});

describe("watchReadiness", () => {
  beforeEach(() => handlers.clear());

  it("refreshes once per burst of mods / repair events and ignores the rest", async () => {
    vi.useFakeTimers();
    const { watchReadiness } = await import("./readiness-source");
    const stale = vi.fn();
    const off = watchReadiness(stale, 400);
    await vi.waitFor(() => expect(handlers.has("l911://event") && handlers.has("mods://active-set")).toBe(true));
    const core = (type: string) => handlers.get("l911://event")?.({ payload: { type, data: {} } });

    core("PerfSample");
    core("ServerConnected");
    vi.advanceTimersByTime(1000);
    expect(stale).not.toHaveBeenCalled();

    core("ModChanged");
    handlers.get("mods://active-set")?.({ payload: { mod_ids: [], at: 0 } });
    core("ProfileActivated");
    vi.advanceTimersByTime(1000);
    expect(stale).toHaveBeenCalledTimes(1);

    core("RepairCompleted");
    vi.advanceTimersByTime(1000);
    core("GameExited");
    vi.advanceTimersByTime(1000);
    expect(stale).toHaveBeenCalledTimes(3);

    off();
    vi.useRealTimers();
  });
});
