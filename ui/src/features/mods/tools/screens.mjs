// Mods screenshots at 1280×760 against the Vite dev server (browser mock data).
// Usage (from ui/): pnpm exec vite --port 5184 & then
//   node src/features/mods/tools/screens.mjs [outDir]
// Uses the system Edge (same engine as WebView2).
import { mkdirSync } from "node:fs";
import { resolve } from "node:path";
import { chromium } from "playwright";

const BASE = process.env.UI_URL ?? "http://localhost:5184";
const OUT = resolve(process.argv[2] ?? "../docs/screens/mods");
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
  await page.waitForTimeout(2200);
  return { ctx, page };
}
const shot = async (page, name) => {
  await page.evaluate(() => document.activeElement instanceof HTMLElement && document.activeElement.blur());
  await page.mouse.move(1270, 750);
  await page.screenshot({ path: `${OUT}/${name}.png` });
  console.log("saved", name);
};
const tab = async (page, name) => {
  await page.getByRole("tab", { name }).click();
  await page.waitForTimeout(900);
};

{
  const { ctx, page } = await open("en", "#/mods");
  await shot(page, "01-installed-list");
  await page.getByPlaceholder("Or paste a file or folder path").fill("C:\\Downloads\\code3-police-pack.oiv");
  await page.getByRole("button", { name: "Inspect" }).click();
  await page.waitForTimeout(1600);
  await shot(page, "02-install-plan");
  await page.getByRole("button", { name: "Install", exact: true }).click();
  await page.waitForTimeout(1200);
  await shot(page, "03-install-progress");
  await page.waitForTimeout(2500);
  await tab(page, /Conflicts/);
  await shot(page, "04-conflicts");
  await tab(page, "Profiles");
  await shot(page, "05-profiles");
  await tab(page, "Weapons");
  await page.waitForTimeout(800);
  await shot(page, "06-weapons");
  await tab(page, "Graphics");
  await shot(page, "07-graphics-visualsettings");
  await page.getByRole("combobox").first().click();
  await page.getByRole("option", { name: "Time cycle" }).click();
  await page.waitForTimeout(900);
  await shot(page, "08-graphics-timecycle");
  await ctx.close();
}
{
  const { ctx, page } = await open("en", "#/mods?fix=mods.review");
  await shot(page, "09-crash-review");
  await ctx.close();
}
{
  const { ctx, page } = await open("ar", "#/mods");
  await shot(page, "10-installed-arabic-rtl");
  await tab(page, "الأسلحة");
  await page.waitForTimeout(800);
  await shot(page, "11-weapons-arabic-rtl");
  await tab(page, "الرسوميات");
  await shot(page, "12-graphics-arabic-rtl");
  await ctx.close();
}
await browser.close();
if (errors.length) {
  console.error("page errors:\n" + errors.join("\n"));
  process.exit(1);
}
