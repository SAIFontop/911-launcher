import { describe, expect, it } from "vitest";
import type { CoreEvent, FiveMPaths } from "../ipc/core.gen";
import type { CrashSummary } from "../../features/crashes/ipc.gen";
import { StepAggregator, uiStepFor } from "./preflight-map";
import { notificationFromEvent } from "./notify-map";
import { buildItem, crashesItem, vramItem } from "./readiness-source";

describe("preflight step mapping", () => {
  it("maps by order slot first, id second", () => {
    expect(uiStepFor("core.game_check", 10)).toBe("game");
    expect(uiStepFor("servers.status", 20)).toBe("server");
    expect(uiStepFor("core.build", 30)).toBe("build");
    expect(uiStepFor("mods.compat", 40)).toBe("mods");
    expect(uiStepFor("mods.whatever", 50)).toBe("profile");
    expect(uiStepFor("repair.cache_light", 60)).toBe("cache");
    expect(uiStepFor("perf.session_tweaks", 70)).toBe("performance");
    expect(uiStepFor("x.between", 75)).toBe("performance");
    expect(uiStepFor("core.launch", 80)).toBe("launch");
    expect(uiStepFor("core.follow", 90)).toBe("monitor");
    expect(uiStepFor("core.follow")).toBe("monitor");
    expect(uiStepFor("mods.profile_apply")).toBe("profile");
    expect(uiStepFor("repair.cache")).toBe("cache");
  });

  it("folds backend steps into the nine UI steps and skips unregistered ones", () => {
    const orders = new Map([
      ["core.game_check", 10],
      ["servers.status", 20],
      ["core.build", 30],
      ["perf.session_tweaks", 70],
      ["perf.extra", 72],
      ["core.launch", 80],
      ["core.follow", 90],
    ]);
    const a = new StepAggregator(orders);
    expect(a.push("core.game_check", "running")).toEqual([{ step: "game", status: "running" }]);
    expect(a.push("core.game_check", "ok")).toEqual([{ step: "game", status: "ok" }]);
    a.push("servers.status", "running");
    expect(a.push("servers.status", "warning")).toEqual([{ step: "server", status: "warn" }]);
    a.push("core.build", "skipped");
    // mods / profile / cache have no backend step: skipped once performance starts.
    expect(a.push("perf.session_tweaks", "running")).toEqual([
      { step: "mods", status: "skipped" },
      { step: "profile", status: "skipped" },
      { step: "cache", status: "skipped" },
      { step: "performance", status: "running" },
    ]);
    expect(a.push("perf.session_tweaks", "ok")).toEqual([{ step: "performance", status: "ok" }]);
    // A second step in the same slot: running again, then the worst result wins.
    expect(a.push("perf.extra", "running")).toEqual([{ step: "performance", status: "running" }]);
    expect(a.push("perf.extra", "warning")).toEqual([{ step: "performance", status: "warn" }]);
    expect(a.push("core.launch", "rolled_back")).toEqual([]);
    expect(a.finish()).toEqual([
      { step: "launch", status: "skipped" },
      { step: "monitor", status: "skipped" },
    ]);
  });
});

describe("notifications from core events", () => {
  const ev = (title: string, message: unknown): CoreEvent => ({
    type: "Notify",
    data: { level: "info", title, message: typeof message === "string" ? message : JSON.stringify(message) },
  });

  it("server_change: pureLevel, single field, several fields", () => {
    const pl = notificationFromEvent(ev("server_change", { key: "abc", name: "Crown RP", changes: [{ field: "pure_level", old: "1", new: "2" }] }));
    expect(pl).toMatchObject({ kind: "server_change", key: "pureLevelChanged", params: { server: "Crown RP", level: "2" }, server_key: "abc" });
    const b = notificationFromEvent(ev("server_change", { key: "abc", name: "Crown RP", changes: [{ field: "enforce_build", old: "3095", new: "3258" }] }));
    expect(b).toMatchObject({ key: "change.enforce_build", params: { server: "Crown RP", value: "3258" } });
    const many = notificationFromEvent(
      ev("server_change", { key: "abc", changes: [{ field: "resources" }, { field: "server_version", new: "v1" }] }),
    );
    expect(many).toMatchObject({ key: "change.multiple", params: { server: "abc" } });
    expect(notificationFromEvent(ev("server_change", "not json"))).toBeNull();
  });

  it("slot_free carries the queue result", () => {
    expect(notificationFromEvent(ev("slot_free", { key: "k1", state: "joined" }))).toMatchObject({ kind: "slot_free", key: "queue.joined", server_key: "k1" });
    expect(notificationFromEvent(ev("slot_free", { key: "k1", state: "failed" }))).toMatchObject({ key: "queue.failed" });
  });

  it("core notices, crashes, FiveM updates; ignores the rest", () => {
    expect(notificationFromEvent(ev("journal_recovered", "2 undone"))).toMatchObject({ kind: "system", key: "core.journal_recovered" });
    expect(notificationFromEvent(ev("something_new", "hello"))).toMatchObject({ kind: "system", key: "core.generic", params: { message: "hello" } });
    const crash = notificationFromEvent({
      type: "CrashDetected",
      data: { crash_id: "c1", signature: "s", summary: "GPU driver", confidence: "likely", at: 1_700_000_000_000 },
    });
    expect(crash).toMatchObject({ kind: "crash", key: "crashDetectedPlain", crash_id: "c1", at: new Date(1_700_000_000_000).toISOString() });
    expect(notificationFromEvent({ type: "FiveMUpdated", data: { new_version: "12913" } })).toMatchObject({ key: "fivemUpdated", params: { build: "12913" } });
    expect(notificationFromEvent({ type: "GameStarted", data: { pid: 1, at: 0 } })).toBeNull();
  });
});

describe("readiness items", () => {
  const paths = { builds: [2802, 3095, 3258], default_build: 3258 } as FiveMPaths;
  const server = (enforce_build: number | null) => ({ enforce_build }) as Parameters<typeof buildItem>[0];

  it("build: enforced vs supported, not enforced, no FiveM", () => {
    expect(buildItem(server(3258), paths)).toMatchObject({ status: "ok", params: { build: 3258 } });
    expect(buildItem(server(3407), paths)).toMatchObject({ status: "warn", params: { build: 3407 } });
    expect(buildItem(server(null), paths)).toMatchObject({ status: "ok", reason: "notEnforced", params: { build: 3258 } });
    expect(buildItem(server(3258), null)).toMatchObject({ status: "unknown", reason: "noFiveM" });
  });

  it("vram: thresholds and missing budget", () => {
    const est = (total_mb: number, budget_mb: number | null) => ({ total_mb, raw_mb: total_mb, factor: null, parts: [], budget_mb });
    expect(vramItem(est(5000, 8188))).toMatchObject({ status: "ok", params: { used: "4.9", total: "8.0" } });
    expect(vramItem(est(7200, 8188))).toMatchObject({ status: "warn" });
    expect(vramItem(est(9000, 8188))).toMatchObject({ status: "danger" });
    expect(vramItem(est(5000, null))).toMatchObject({ status: "unknown" });
    expect(vramItem(null)).toMatchObject({ status: "unknown", reason: "error" });
  });

  it("crashes: only this server, repeated signature = danger", () => {
    const row = (server_key: string | null, signature: string) => ({ server_key, signature }) as CrashSummary;
    expect(crashesItem("a", [])).toMatchObject({ status: "ok", params: { count: 0 } });
    expect(crashesItem("a", [row("b", "x"), row("a", "x")])).toMatchObject({ status: "warn", params: { count: 1 } });
    expect(crashesItem("a", [row("a", "x"), row("a", "y"), row("a", "x")])).toMatchObject({ status: "danger", params: { count: 2 } });
    expect(crashesItem("a", null)).toMatchObject({ status: "unknown" });
  });
});
