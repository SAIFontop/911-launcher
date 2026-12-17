// README screenshots at 1440×900 against the Vite dev server (synthetic mock data only).
// From ui/: `pnpm dev`, then `node src/readme-screens.mjs [outDir] [baseUrl]`. Uses the system Edge.
import { mkdirSync } from "node:fs";
import { resolve } from "node:path";
import { chromium } from "playwright";

const OUT = resolve(process.argv[2] ?? "../docs/screens/readme");
const BASE = process.argv[3] ?? "http://localhost:5173";
const PAGES = [
  ["play", "/"],
  ["mods", "/mods"],
  ["files", "/files"],
  ["repair", "/repair"],
  ["crashes", "/crashes"],
  ["performance", "/performance"],
  ["settings", "/settings"],
];
mkdirSync(OUT, { recursive: true });
const browser = await chromium.launch({ channel: "msedge" });
const errors = [];
for (const lang of ["en", "ar"]) {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 });
  await ctx.addInitScript((lang) => {
    localStorage.setItem("l911.prefs", JSON.stringify({ state: { language: lang, accent: "siren", selectedServerKey: null, profileByServer: {} }, version: 1 }));
  }, lang);
  const page = await ctx.newPage();
  page.on("pageerror", (e) => errors.push(`${lang}: ${e}`));
  for (const [name, hash] of PAGES) {
    if (lang === "ar" && name !== "play") continue;
    await page.goto(`${BASE}/#${hash}`);
    await page.waitForTimeout(2200);
    await page.screenshot({ path: resolve(OUT, `${name}-${lang}.png`) });
  }
  await ctx.close();
}
await browser.close();
if (errors.length) {
  console.error(errors.join("\n"));
  process.exit(1);
}
console.log(`screens → ${OUT}`);
