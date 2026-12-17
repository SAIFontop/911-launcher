import type { Favorite, Framework, Server, ServerSummary } from "../models";

/**
 * Fictional servers only. No real community names, no game art:
 * every banner is the generated fallback art (banner_url = null).
 */
interface Seed {
  key: string;
  name_raw: string;
  name_plain: string;
  project_name: string;
  description: string;
  clients: number;
  max_clients: number;
  country: string;
  locale: string;
  tags: string[];
  framework: Framework;
  pure_level: number;
  enforce_build: number;
  color: string;
  ping_ms: number;
  endpoint: string;
  kind: "direct" | "relay" | "cdn_proxy";
}

const FRAMEWORK_RESOURCE: Record<Framework, string> = {
  QBCore: "qb-core",
  Qbox: "qbx_core",
  ESX: "es_extended",
  vRP: "vrp",
  ND: "ND_Core",
  Standalone: "mapmanager",
  Unknown: "",
};

const SEEDS: Seed[] = [
  {
    key: "k7nq3x",
    name_raw: "^1Nightfall ^7City RP ^4| Arabic Serious RP",
    name_plain: "Nightfall City RP | Arabic Serious RP",
    project_name: "Nightfall City RP",
    description: "Serious Arabic roleplay after dark",
    clients: 187,
    max_clients: 256,
    country: "SA",
    locale: "ar-SA",
    tags: ["Roleplay", "Arabic", "Serious RP", "Whitelist"],
    framework: "QBCore",
    pure_level: 1,
    enforce_build: 3258,
    color: "#7B5CFF",
    ping_ms: 42,
    endpoint: "cfx.re/join/k7nq3x",
    kind: "relay",
  },
  {
    key: "d2lmr8",
    name_raw: "^3Desert Line ^7Roleplay",
    name_plain: "Desert Line Roleplay",
    project_name: "Desert Line Roleplay",
    description: "Open-world economy across the dunes",
    clients: 96,
    max_clients: 128,
    country: "AE",
    locale: "ar-AE",
    tags: ["Roleplay", "Economy", "Arabic", "Jobs"],
    framework: "ESX",
    pure_level: 0,
    enforce_build: 3095,
    color: "#FF8A3D",
    ping_ms: 18,
    endpoint: "203.0.113.77:30120",
    kind: "direct",
  },
  {
    key: "h9pt4c",
    name_raw: "^4Harbor ^7Patrol ^1911",
    name_plain: "Harbor Patrol 911",
    project_name: "Harbor Patrol 911",
    description: "Emergency services first",
    clients: 64,
    max_clients: 64,
    country: "US",
    locale: "en-US",
    tags: ["Police", "EMS", "Fire", "Realistic"],
    framework: "Qbox",
    pure_level: 2,
    enforce_build: 3258,
    color: "#2F7BFF",
    ping_ms: 128,
    endpoint: "play.harborpatrol.example:30120",
    kind: "cdn_proxy",
  },
  {
    key: "c4vl1z",
    name_raw: "^2Crown Valley ^7RP",
    name_plain: "Crown Valley RP",
    project_name: "Crown Valley RP",
    description: "Small-town stories, big community",
    clients: 412,
    max_clients: 512,
    country: "GB",
    locale: "en-GB",
    tags: ["Roleplay", "Community", "Legal RP", "Gangs"],
    framework: "QBCore",
    pure_level: 2,
    enforce_build: 3258,
    color: "#1FC08A",
    ping_ms: 96,
    endpoint: "cfx.re/join/c4vl1z",
    kind: "relay",
  },
  {
    key: "n3ond5",
    name_raw: "^6Neon District ^7Racing",
    name_plain: "Neon District Racing",
    project_name: "Neon District",
    description: "Street racing and drift nights",
    clients: 54,
    max_clients: 64,
    country: "DE",
    locale: "de-DE",
    tags: ["Racing", "Drift", "Tuning", "Events"],
    framework: "Standalone",
    pure_level: 0,
    enforce_build: 2944,
    color: "#FF3DB8",
    ping_ms: 74,
    endpoint: "198.51.100.10:30120",
    kind: "direct",
  },
  {
    key: "j8nd2w",
    name_raw: "^3Najd ^7Nights",
    name_plain: "Najd Nights",
    project_name: "Najd Nights",
    description: "Gulf roleplay with a desert soul",
    clients: 241,
    max_clients: 300,
    country: "SA",
    locale: "ar-SA",
    tags: ["Roleplay", "Arabic", "Cars", "Whitelist"],
    framework: "ESX",
    pure_level: 1,
    enforce_build: 3258,
    color: "#E8A23A",
    ping_ms: 35,
    endpoint: "cfx.re/join/j8nd2w",
    kind: "relay",
  },
];

function toServer(s: Seed): Server {
  return {
    key: s.key,
    name_raw: s.name_raw,
    name_plain: s.name_plain,
    project_name: s.project_name,
    description: s.description,
    clients: s.clients,
    max_clients: s.max_clients,
    gametype: s.tags[0] ?? "Freeroam",
    mapname: "San Andreas",
    locale: s.locale,
    country: s.country,
    tags: s.tags,
    resources: [FRAMEWORK_RESOURCE[s.framework], "oxmysql", "pma-voice", "ox_lib", "spawnmanager"],
    server_version: "FXServer-master v1.0.0.12913 win32",
    enforce_build: s.enforce_build,
    pure_level: s.pure_level,
    onesync: true,
    framework: s.framework,
    anticheat: [],
    banner_url: null,
    icon_version: null,
    discord: null,
    connect_endpoints: [s.endpoint],
    endpoint: {
      address: s.endpoint,
      kind: s.kind,
      country: s.country,
      asn: null,
    },
    owner_name: null,
    upvote_power: 0,
    last_seen: "2026-12-17T00:00:00Z",
  };
}

export const MOCK_SERVERS: ServerSummary[] = SEEDS.map((s) => ({
  server: toServer(s),
  color: s.color,
  ping_ms: s.ping_ms,
}));

export const MOCK_FAVORITES: Favorite[] = [
  { server_key: "k7nq3x", profile_id: "cinematic", added_at: "2026-11-02T19:00:00Z" },
  { server_key: "d2lmr8", profile_id: "balanced", added_at: "2026-11-10T19:00:00Z" },
  { server_key: "h9pt4c", profile_id: "performance", added_at: "2026-11-18T19:00:00Z" },
  { server_key: "c4vl1z", profile_id: null, added_at: "2026-11-30T19:00:00Z" },
  { server_key: "n3ond5", profile_id: "performance", added_at: "2026-12-04T19:00:00Z" },
];
