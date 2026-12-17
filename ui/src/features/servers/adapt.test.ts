import { describe, expect, it } from "vitest";
import {
  activeFilterCount,
  connectCommand,
  DEFAULT_FILTERS,
  errorKey,
  peakIntensity,
  rowToSummary,
  samplesToSeries,
  slotDayHour,
  toggleTag,
  toListFilters,
  viewToSummary,
} from "./adapt";
import type { ServerRow, ServerView } from "./ipc.gen";
import en from "@/i18n/en.json";

const row: ServerRow = {
  key: "abc123",
  name_plain: "Sample Server 1",
  project_name: null,
  description: "Sample description",
  clients: 12,
  max_clients: 64,
  locale: "ar-SA",
  country: "SA",
  tags: ["roleplay"],
  framework: "Unknown",
  framework_source: "none",
  banner_url: undefined,
  endpoint_kind: "relay",
  upvote_power: 3,
  allowlisted: false,
  favorite: true,
  ping_ms: undefined,
  color: "#2F7BFF",
};

describe("servers adapters", () => {
  it("maps a list row to a card entry with nulls, never undefined", () => {
    const s = rowToSummary(row);
    expect(s.server.key).toBe("abc123");
    expect(s.server.banner_url).toBeNull();
    expect(s.server.endpoint).toBeNull();
    expect(s.ping_ms).toBeNull();
    expect(s.color).toBe("#2F7BFF");
  });

  it("maps a view and keeps only the announced address", () => {
    const v: ServerView = {
      server: {
        key: "abc123",
        name_raw: "^1Sample",
        name_plain: "Sample",
        clients: 1,
        max_clients: 2,
        gametype: "",
        mapname: "",
        tags: [],
        resources: ["qb-core"],
        framework: "QBCore",
        framework_source: "resources",
        anticheat: [],
        connect_endpoints: ["https://relay-x.users.cfx.re/"],
        endpoint: { address: "https://relay-x.users.cfx.re/", kind: "relay", source: "api" },
        upvote_power: 0,
        allowlisted: false,
        last_seen: "2026-12-17T00:00:00Z",
      },
      color: "#FF0000",
      ping_ms: 41,
      favorite: false,
      known_endpoints: [],
    };
    const s = viewToSummary(v);
    expect(s.server.endpoint).toEqual({ address: "https://relay-x.users.cfx.re/", kind: "relay", country: null, asn: null });
    expect(s.server.project_name).toBeNull();
    expect(s.ping_ms).toBe(41);
  });

  it("turns page filters into backend filters", () => {
    expect(toListFilters(DEFAULT_FILTERS)).toMatchObject({ countries: [], frameworks: [], hide_empty: true, build: null });
    const f = { ...DEFAULT_FILTERS, country: "SA", framework: "QBCore" as const, kind: "direct" as const, tags: ["pvp"] };
    expect(toListFilters(f)).toMatchObject({ countries: ["SA"], frameworks: ["QBCore"], endpoint_kinds: ["direct"], tags: ["pvp"] });
    expect(activeFilterCount(DEFAULT_FILTERS)).toBe(0);
    expect(activeFilterCount({ ...f, query: "x", sort: "name" })).toBe(4);
  });

  it("toggles tags case-insensitively", () => {
    expect(toggleTag([], "PVP")).toEqual(["pvp"]);
    expect(toggleTag(["pvp"], "PvP")).toEqual([]);
  });

  it("builds history series and the peak grid", () => {
    expect(samplesToSeries([{ at: 2000, clients: 5 }, { at: 1000, clients: 3 }])).toEqual([[1, 2], [3, 5]]);
    expect(peakIntensity([null, 10, 5, 0])).toEqual([null, 1, 0.5, 0]);
    expect(peakIntensity([null, 0])).toEqual([null, 0]);
    expect(slotDayHour(0)).toEqual({ day: 0, hour: 0 });
    expect(slotDayHour(167)).toEqual({ day: 6, hour: 23 });
  });

  it("maps backend error codes to existing strings", () => {
    const srv = (en as unknown as { srv: { error: Record<string, string> } }).srv.error;
    for (const code of ["network", "timeout", "http", "not_found", "api_paused", "invalid_response", "unknown_server", "busy", "db", "players_hidden"]) {
      const key = errorKey({ code: `servers.${code}`, message_key: "", detail: null });
      expect(key).toBe(`srv.error.${code}`);
      expect(srv[code]).toBeTruthy();
    }
    expect(errorKey({ code: "core.game_running" })).toBe("srv.error.generic");
    expect(errorKey(new Error("x"))).toBe("srv.error.generic");
    expect(connectCommand("cfx.re/join/abc123")).toBe("connect cfx.re/join/abc123");
  });
});
