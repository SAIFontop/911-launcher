// Performance screenshots at 1280×760 against the Vite dev server (browser mock data).
// Usage (from ui/): pnpm exec vite --port 5181 & then
//   node src/features/performance/tools/screens.mjs [outDir]
// Uses the system Edge (same engine as WebView2). The overlay-over-desktop shot is taken from the
// real Tauri window, not here.
import { mkdirSync } from "node:fs";
import { resolve } from "node:path";
import { chromium } from "playwright";

const BASE = process.env.UI_URL ?? "http://localhost:5181";
const OUT = resolve(process.argv[2] ?? "../docs/screens/perf");
mkdirSync(OUT, { recursive: true });
const browser = await chromium.launch({ channel: "msedge" });
const errors = [];

async function open(lang, path) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 760 }, deviceScaleFactor: 1 });
  await ctx.addInitScript((lang) => {
    localStorage.setItem(
      "l911.prefs",
      JSON.stringify({ state: { language: lang, accent: "siren", selectedServerKey: null, profileByServer: {} }, version: 1 }),
    );
  }, lang);
  const page = await ctx.newPage();
  page.on("pageerror", (e) => errors.push(`${path}: ${e}`));
  page.on("console", (m) => m.type() === "error" && errors.push(`${path}: ${m.text()}`));
  await page.goto(`${BASE}/${path}`);
  await page.waitForTimeout(2600);
  return { ctx, page };
}
const shot = async (page, name) => {
  await page.evaluate(() => document.activeElement instanceof HTMLElement && document.activeElement.blur());
  await page.mouse.move(1270, 750);
  await page.screenshot({ path: `${OUT}/${name}.png` });
  console.log("saved", name);
};

{
  const { ctx, page } = await open("en", "#/performance");
  await shot(page, "01-live-frametime");
  await page.getByRole("tab", { name: "Compare" }).click();
  await page.waitForTimeout(900);
  await shot(page, "02-benchmark-compare");
  await page.getByRole("tab", { name: "Tweaks" }).click();
  await page.waitForTimeout(900);
  await shot(page, "03-tweaks");
  await page.getByRole("button", { name: "Auto-tune" }).click();
  await page.waitForTimeout(500);
  await page.getByRole("button", { name: "Start" }).click();
  await page.waitForTimeout(700);
  await shot(page, "04-autotune-drawer");
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Benchmark 60 s" }).click();
  await page.waitForTimeout(3300);
  await shot(page, "05-benchmark-running");
  await ctx.close();
}
{
  const { ctx, page } = await open("ar", "#/performance");
  await shot(page, "06-live-arabic-rtl");
  await page.getByRole("tab", { name: "التعديلات" }).click();
  await page.waitForTimeout(900);
  await shot(page, "07-tweaks-arabic-rtl");
  await ctx.close();
}
{
  const ctx = await browser.newContext({ viewport: { width: 360, height: 150 }, deviceScaleFactor: 2 });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => errors.push(`overlay: ${e}`));
  await page.goto(`${BASE}/src/features/performance/overlay.html`);
  await page.waitForTimeout(2200);
  await page.screenshot({ path: `${OUT}/08-overlay-component.png`, omitBackground: true });
  console.log("saved 08-overlay-component");
  await ctx.close();
}
await browser.close();
if (errors.length) {
  console.error("page errors:\n" + errors.join("\n"));
  process.exit(1);
}
