import { beforeEach, describe, expect, it, vi } from "vitest";
import type { PreflightEvent } from "../models";

/**
 * The real launcher source against a fake Tauri: `listen` handlers are captured so the test can
 * emit backend events in the order the servers' auto-queue produces them (service.rs `queue_start`):
 * `servers://queue` joining → preflight steps → `GameStarted` → `servers://queue` joined.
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

const emit = (name: string, payload: unknown) => handlers.get(name)?.({ payload });
const step = (session_id: string, s: string, status: string) => emit("preflight://step", { session_id, step: s, status, detail: null });
const flush = () => new Promise((r) => setTimeout(r, 0));

const ORDERS = [
  { id: "core.game_check", order: 10 },
  { id: "servers.status", order: 20 },
  { id: "core.build", order: 30 },
  { id: "core.launch", order: 80 },
  { id: "core.follow", order: 90 },
];

beforeEach(() => {
  handlers.clear();
  invoke.mockReset();
  invoke.mockImplementation(async (cmd: string) => {
    if (cmd === "core_status") return { preflight_steps: ORDERS };
    if (cmd === "core_game_status") return { running: true };
    throw new Error(`unexpected ${cmd}`);
  });
});

async function source() {
  vi.resetModules();
  const { createLauncherSource } = await import("./launcher-source");
  const src = createLauncherSource();
  await flush();
  return src;
}

describe("auto-queue adoption (integration #9)", () => {
  it("reports a queue join and follows its preflight, including steps sent before adopt", async () => {
    const src = await source();
    const joins: [string, number][] = [];
    src.onAutoJoin!((key, at) => joins.push([key, at]));
    emit("servers://queue", { key: "abc", state: "waiting", started_at: 0, clients: 64, max_clients: 64, checks: 1, detail: null });
    expect(joins).toEqual([]);
    emit("servers://queue", { key: "abc", state: "joining", started_at: 0, clients: 63, max_clients: 64, checks: 2, detail: null });
    expect(joins.map((j) => j[0])).toEqual(["abc"]);

    // core starts the run before Play adopts it.
    step("run-1", "core.game_check", "running");
    step("run-1", "core.game_check", "ok");
    const events: PreflightEvent[] = [];
    src.adopt!({ server_key: "abc", profile_id: null }, (e) => events.push(e), joins[0][1]);
    step("run-1", "servers.status", "running");
    await flush();
    step("run-1", "servers.status", "ok");
    step("run-1", "core.launch", "running");
    emit("l911://event", { type: "GameStarted", data: { pid: 1, build: 3258, at: 0 } });
    step("run-1", "core.launch", "ok");
    emit("servers://queue", { key: "abc", state: "joined", started_at: 0, clients: 63, max_clients: 64, checks: 2, detail: null });
    await flush();

    const steps = events.filter((e) => e.type === "step").map((e) => `${e.step}:${e.status}`);
    expect(steps.slice(0, 2)).toEqual(["game:running", "game:ok"]);
    expect(steps).toContain("server:ok");
    expect(steps).toContain("launch:running");
    expect(events.filter((e) => e.type === "game-started")).toHaveLength(1);
    expect(events.some((e) => e.type === "failed")).toBe(false);
    // Adopting never calls join itself.
    expect(invoke.mock.calls.map((c) => c[0])).not.toContain("plugin:l911-servers|join");
  });

  it("a failed queue join fails the adopted run with the backend's error", async () => {
    const src = await source();
    const events: PreflightEvent[] = [];
    const since = Date.now();
    emit("servers://queue", { key: "abc", state: "joining", started_at: 0, clients: 1, max_clients: 2, checks: 1, detail: null });
    src.adopt!({ server_key: "abc", profile_id: null }, (e) => events.push(e), since);
    await flush();
    step("run-2", "core.game_check", "running");
    step("run-2", "core.build", "failed");
    emit("servers://queue", { key: "abc", state: "failed", started_at: 0, clients: 1, max_clients: 2, checks: 1, detail: "core.build_mismatch" });
    await flush();
    expect(events.at(-1)).toEqual({ type: "failed", step: "build", reason: "errors.core.build_mismatch" });
  });

  it("steps of another run before the queue joined are not taken", async () => {
    const src = await source();
    step("old", "core.game_check", "running");
    await new Promise((r) => setTimeout(r, 5));
    const since = Date.now();
    const events: PreflightEvent[] = [];
    src.adopt!({ server_key: "abc", profile_id: null }, (e) => events.push(e), since);
    await flush();
    step("new", "core.game_check", "ok");
    expect(events.filter((e) => e.type === "step").map((e) => `${e.step}:${e.status}`)).toEqual(["game:ok"]);
  });
});
