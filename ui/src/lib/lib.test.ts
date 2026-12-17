import { describe, expect, it } from "vitest";
import { filterGroups, fuzzyScore, type CommandGroup } from "@/design/CommandPalette";
import { createMockSource } from "./data/mock-source";
import { displayName, formatElapsed, pingLevel, seededRandom, wheelToHorizontal, withAlpha } from "./format";
import { MOCK_FAVORITES, MOCK_SERVERS } from "./mock/servers";

describe("format", () => {
  it("colours ping per SYSTEM.md 2.1: green < 60, yellow < 120, red ≥ 120", () => {
    expect(pingLevel(0)).toBe("ok");
    expect(pingLevel(59)).toBe("ok");
    expect(pingLevel(60)).toBe("warn");
    expect(pingLevel(119)).toBe("warn");
    expect(pingLevel(120)).toBe("danger");
    expect(pingLevel(null)).toBe("unknown");
  });

  it("formats elapsed time", () => {
    expect(formatElapsed(0)).toBe("00:00");
    expect(formatElapsed(65_000)).toBe("01:05");
    expect(formatElapsed(3_725_000)).toBe("01:02:05");
  });

  it("prefers the project name", () => {
    expect(displayName({ project_name: "Alpha", name_plain: "alpha | long" })).toBe("Alpha");
    expect(displayName({ project_name: null, name_plain: " beta " })).toBe("beta");
  });

  it("maps the wheel to horizontal scroll, mirrored in RTL", () => {
    expect(wheelToHorizontal(0, 100, false)).toBe(100);
    expect(wheelToHorizontal(0, 100, true)).toBe(-100);
    expect(wheelToHorizontal(40, 10, false)).toBe(40);
  });

  it("seeded random is deterministic per seed", () => {
    const a = seededRandom("k7nq3x");
    const b = seededRandom("k7nq3x");
    const c = seededRandom("other");
    const sa = [a(), a(), a()];
    expect([b(), b(), b()]).toEqual(sa);
    expect(c()).not.toBe(sa[0]);
    expect(sa.every((x) => x >= 0 && x < 1)).toBe(true);
  });

  it("adds alpha to hex colours", () => {
    expect(withAlpha("#FF2D55", 0.5)).toBe("rgba(255, 45, 85, 0.5)");
  });
});

describe("mock data layer", () => {
  const src = createMockSource();

  it("serves fictional servers with complete SYSTEM.md 2.1 models", async () => {
    const list = await src.servers.list();
    expect(list.length).toBeGreaterThanOrEqual(5);
    for (const { server, color } of list) {
      expect(server.banner_url).toBeNull(); // no third-party art
      expect(server.clients).toBeLessThanOrEqual(server.max_clients);
      expect(server.resources.length).toBeGreaterThan(0);
      expect(color).toMatch(/^#[0-9A-F]{6}$/i);
      expect(server.endpoint?.kind).toMatch(/^(direct|relay|cdn_proxy|private)$/);
    }
  });

  it("favorites point at existing servers", async () => {
    const favs = await src.servers.favorites();
    expect(favs.every((f) => MOCK_SERVERS.some((s) => s.server.key === f.server_key))).toBe(true);
    expect(favs).toEqual(MOCK_FAVORITES);
  });

  it("readiness returns the five Play checks", async () => {
    for (const { server } of MOCK_SERVERS) {
      const r = await src.readiness.check(server.key, "cinematic");
      expect(r.map((i) => i.id)).toEqual(["build", "mods", "cache", "vram", "crashes"]);
    }
  });

  it("pauses mods only when pureLevel blocks them", async () => {
    const open = await src.readiness.check("d2lmr8", "cinematic"); // pureLevel 0
    const strict = await src.readiness.check("c4vl1z", "cinematic"); // pureLevel 2
    expect(open.find((i) => i.id === "mods")!.status).toBe("ok");
    expect(strict.find((i) => i.id === "mods")!.status).toBe("warn");
  });

  it("returns copies, so screens cannot mutate the source", async () => {
    const a = await src.servers.list();
    a[0].server.clients = -1;
    const b = await src.servers.list();
    expect(b[0].server.clients).not.toBe(-1);
  });
});

describe("command palette search", () => {
  it("ranks contiguous matches above scattered ones", () => {
    expect(fuzzyScore("crown", "Crown Valley RP")).toBeGreaterThan(fuzzyScore("crown", "Car Rental Of West Neon"));
    expect(fuzzyScore("zzz", "Crown Valley RP")).toBe(-1);
    expect(fuzzyScore("", "anything")).toBe(0);
  });

  it("filters groups and drops empty ones", () => {
    const noop = () => {};
    const groups: CommandGroup[] = [
      { id: "a", label: "A", items: [{ id: "1", label: "Servers", onSelect: noop }] },
      { id: "b", label: "B", items: [{ id: "2", label: "Settings", keywords: ["language"], onSelect: noop }] },
    ];
    expect(filterGroups(groups, "lang").map((g) => g.id)).toEqual(["b"]);
    expect(filterGroups(groups, "").length).toBe(2);
    expect(filterGroups(groups, "qqq")).toEqual([]);
  });
});
