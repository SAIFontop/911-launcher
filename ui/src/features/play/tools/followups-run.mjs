// Real-app check of the wave-4 follow-ups (ping on Play and Servers, connection history,
// stats backfill on the shared Chart). Read-only: it never presses PLAY.
//
// 1. Start the app on its own data folder (PowerShell, repo root; core root = %LOCALAPPDATA%\911Launcher):
//      $env:LOCALAPPDATA = "<scratch>"     # settings\app.json there may point paths.fivem_app at the real FiveM.app
//      $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9391"
//      pnpm tauri dev --no-watch --config '{"identifier":"app.l911.launcher.followups","build":{"devUrl":"http://localhost:5291","beforeDevCommand":"pnpm --dir ui dev --port 5291 --strictPort"}}'
// 2. From ui/: node src/features/play/tools/followups-run.mjs [outDir]
import { chromium } from "playwright";
import { mkdirSync } from "node:fs";
import { join } from "node:path";

const outDir = process.argv[2] ?? "../docs/screens/followups";
mkdirSync(outDir, { recursive: true });
const browser = await chromium.connectOverCDP("http://127.0.0.1:9391");
const page = browser.contexts().flatMap((c) => c.pages()).find((p) => p.url().includes("localhost:5291"));
if (!page) throw new Error("app page not found on CDP 9391");
const log = (o) => console.log(JSON.stringify(o));
const shot = async (name) => {
  await page.mouse.move(640, 40);
  await page.waitForTimeout(300);
  await page.screenshot({ path: join(outDir, name), scale: "css" });
  log({ shot: name });
};
const invoke = (cmd, args) => page.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a), [cmd, args ?? {}]);
const go = async (hash) => {
  await page.evaluate((h) => (location.hash = h), hash);
  await page.waitForTimeout(800);
};

// --- backend facts ---
const status = await invoke("plugin:l911-servers|status");
log({ servers_status: { count: status.count, list_at: status.list_at ?? null } });
const conns = await invoke("plugin:l911-servers|connections", { since: 0, until: Date.now() });
log({ connections: conns.length, rows: conns.map((c) => ({ at: new Date(c.connected_at).toISOString(), end: c.disconnected_at && new Date(c.disconnected_at).toISOString(), source: c.source, endpoint: c.endpoint, server: c.server_name, reason: c.reason, build: c.build })) });

// --- Play: real ping for the selected server ---
await go("#/");
await page.waitForFunction(() => document.querySelector('[data-page="play"] h1, [data-page="play"] [data-play-state]'), null, { timeout: 60_000 });
// The list refresh needs the network; then the selected server is pinged.
let ping = null;
for (let i = 0; i < 40 && ping == null; i++) {
  await page.waitForTimeout(1500);
  ping = await page.evaluate(() => {
    const tag = [...document.querySelectorAll('[data-page="play"] span, [data-page="play"] div')].find((e) => /^\d+\s?ms$/.test(e.textContent?.trim() ?? ""));
    return tag?.textContent?.trim() ?? null;
  });
}
const selected = await page.evaluate(() => JSON.parse(localStorage.getItem("l911.prefs") ?? "{}")?.state?.selectedServerKey ?? null);
log({ play_ping: ping, selected });
await shot("01-play-ping.png");
if (selected) log({ latency_cmd: await invoke("plugin:l911-servers|latency", { key: selected }) });

// --- Servers: details drawer shows the TCP ping ---
await go("#/servers");
await page.waitForTimeout(2500);
const row = page.locator('[data-page="servers"] [role="row"], [data-page="servers"] article, [data-page="servers"] button').filter({ hasText: /\d+\s*\/\s*\d+/ }).first();
if (await row.count()) {
  await row.click();
  await page.waitForTimeout(4000);
}
await shot("02-servers-ping.png");

// --- Stats: shared Chart, avg ping, backfilled history ---
await go("#/stats");
await page.waitForTimeout(3500);
await shot("03-stats-chart.png");
await page.locator('[data-testid="stats-scroll"]').evaluate((el) => el.scrollTo(0, 420)).catch(() => {});
await page.waitForTimeout(800);
await shot("04-stats-perf-ping.png");
const st = await invoke("plugin:l911-stats|status");
const sessions = await invoke("plugin:l911-stats|sessions", { range: "all" });
log({ stats_status: st, sessions_total: sessions.length, without_pid_and_fps: sessions.filter((s) => s.avg_fps == null && s.server_key != null).length });
log({ backfill_again: await invoke("plugin:l911-stats|import_connections", { items: [] }) });
await browser.close();
