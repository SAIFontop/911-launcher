// Real-app check of the READY panel's Mods and Cache lines (l911-mods compat, l911-repair cache_info).
// Read-only: it never presses PLAY and never runs a fix. Start the app as in followups-run.mjs, then
// from ui/: node src/features/play/tools/ready-run.mjs [outDir]
import { chromium } from "playwright";
import { mkdirSync } from "node:fs";
import { join } from "node:path";

const outDir = process.argv[2] ?? "../docs/screens/followups";
mkdirSync(outDir, { recursive: true });
const browser = await chromium.connectOverCDP("http://127.0.0.1:9391");
const page = browser.contexts().flatMap((c) => c.pages()).find((p) => p.url().includes("localhost:5291"));
if (!page) throw new Error("app page not found on CDP 9391");
const log = (o) => console.log(JSON.stringify(o));
const invoke = (cmd, args) => page.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a), [cmd, args ?? {}]).catch((e) => ({ error: e?.code ?? String(e) }));

await page.evaluate(() => (location.hash = "#/"));
await page.waitForFunction(() => document.querySelector('[data-page="play"]'), null, { timeout: 60_000 });

// Wait until both lines carry a value (not the "—" of an unanswered line).
const lineText = (label) =>
  page.evaluate((l) => {
    const el = [...document.querySelectorAll('[data-page="play"] *')].find((e) => e.children.length === 0 && e.textContent?.trim() === l);
    const row = el?.closest("li, button, [role='button'], div");
    return row?.parentElement?.textContent?.replace(/\s+/g, " ").trim() ?? null;
  }, label);
let mods = null;
let cache = null;
for (let i = 0; i < 40; i++) {
  mods = await lineText("Mods");
  cache = await lineText("Cache");
  if (mods && cache && !/—/.test(mods) && !/—/.test(cache)) break;
  await page.waitForTimeout(1000);
}
log({ ready_mods_row: mods, ready_cache_row: cache });

const key = await page.evaluate(() => JSON.parse(localStorage.getItem("l911.prefs") ?? "{}")?.state?.selectedServerKey ?? null);
const server = key ? await invoke("plugin:l911-servers|get", { key }) : null;
const level = server?.server?.pure_level ?? 0;
const compat = await invoke("plugin:l911-mods|compat", { pureLevel: level, serverKey: key });
const info = await invoke("plugin:l911-repair|cache_info", { full: null });
log({ selected: key, pure_level: level, compat: compat.error ? compat : { pure_level: compat.pure_level, allowed: compat.allowed.length, blocked: compat.blocked.length, conflicts: compat.conflicts } });
log({ cache_info: info.error ? info : { data_dir: info.data_dir, size_mb: Math.round(info.size_bytes / 2 ** 20), limit_mb: Math.round(info.limit_bytes / 2 ** 20), cleanable_mb: Math.round(info.cleanable_bytes / 2 ** 20) } });

await page.mouse.move(640, 40);
await page.waitForTimeout(300);
await page.screenshot({ path: join(outDir, "05-ready-mods-cache.png"), scale: "css" });
log({ shot: "05-ready-mods-cache.png" });

// The Cache line's drawer: the "why" and the size sentence.
const cacheLabel = page.locator('[data-page="play"]').getByText("Cache", { exact: true }).first();
if (await cacheLabel.count()) {
  await cacheLabel.click();
  await page.waitForTimeout(900);
  await page.screenshot({ path: join(outDir, "06-ready-cache-drawer.png"), scale: "css" });
  log({ shot: "06-ready-cache-drawer.png" });
  await page.keyboard.press("Escape");
}
await browser.close();
