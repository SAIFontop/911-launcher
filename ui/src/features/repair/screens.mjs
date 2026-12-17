// Repair section screenshots at 1280×760 against the Vite dev server (synthetic mock data only).
// From ui/: `pnpm dev`, then `node src/features/repair/screens.mjs [outDir] [baseUrl]`. Uses the system Edge.
import { mkdirSync } from "node:fs";
import { resolve } from "node:path";
import { chromium } from "playwright";
const OUT = resolve(process.argv[2] ?? "../docs/screens/repair");
const BASE = process.argv[3] ?? process.env.UI_URL ?? "http://localhost:5173";
mkdirSync(OUT, { recursive: true });
const browser = await chromium.launch({ channel: "msedge" });
const errors = [];

async function open(lang, mock, hash = "/repair") {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 760 }, deviceScaleFactor: 1 });
  await ctx.addInitScript(
    ([lang, mock]) => {
      localStorage.setItem(
        "l911.prefs",
        JSON.stringify({ state: { language: lang, accent: "siren", selectedServerKey: null, profileByServer: {} }, version: 1 }),
      );
      if (mock) localStorage.setItem("l911.repair.mock", mock);
      else localStorage.removeItem("l911.repair.mock");
    },
    [lang, mock],
  );
  const page = await ctx.newPage();
  page.on("pageerror", (e) => errors.push(`${lang}: ${e}`));
  page.on("console", (m) => m.type() === "error" && errors.push(`${lang}: ${m.text()}`));
  await page.goto(`${BASE}/#${hash}`);
  await page.waitForTimeout(1500);
  return { ctx, page };
}
const shot = async (page, name) => {
  await page.screenshot({ path: `${OUT}/${name}.png` });
  console.log("saved", name);
};

{
  // idle → scanning → results → fix confirm → done
  const { ctx, page } = await open("en", null);
  await shot(page, "01-idle");
  await page.getByTestId("scan-ring").click();
  await page.waitForTimeout(1100);
  await shot(page, "02-scanning");
  await page.waitForSelector('[data-testid="repair-results"]');
  await page.waitForTimeout(900);
  await shot(page, "03-results");
  await page.locator('[data-check-id="sys.conflicting_software"] button[aria-expanded]').click();
  await page.waitForTimeout(300);
  await shot(page, "04-results-details");
  await page.locator('[data-check-id="sys.conflicting_software"] button[aria-expanded]').click();
  await page.locator('[data-check-id="cache.size"] [data-fix-id]').first().click();
  await page.waitForSelector('[data-testid="fix-plan"]');
  await page.waitForTimeout(600);
  await shot(page, "05-fix-confirm");
  await page.getByTestId("fix-apply").click();
  await page.waitForTimeout(500);
  await shot(page, "06-fix-applying");
  await page.waitForSelector('[data-testid="fix-outcome"]');
  await page.waitForTimeout(700);
  await shot(page, "07-fix-done");
  await page.keyboard.press("Escape");
  await page.waitForTimeout(3500);
  await page.getByTestId("fix-all").click();
  await page.waitForSelector('[data-testid="fix-plan"]');
  await page.waitForTimeout(600);
  await shot(page, "08-repair-all-confirm");
  await page.keyboard.press("Escape");
  await page.waitForTimeout(500);
  await page.locator('[data-check-id="sys.gpu_driver"] [data-fix-id]').first().click();
  await page.waitForSelector('[data-testid="fix-guidance"]');
  await page.waitForTimeout(600);
  await shot(page, "09-guidance");
  await page.keyboard.press("Escape");
  await page.waitForTimeout(500);
  await page.getByTestId("reset-open").click();
  await page.waitForSelector('[data-testid="fix-plan"]');
  await page.waitForTimeout(600);
  await shot(page, "10-reset-confirm");
  await ctx.close();
}
{
  const { ctx, page } = await open("en", "scanned", "/repair?fix=repair.cache_clean_full");
  await page.waitForSelector('[data-testid="fix-plan"]');
  await page.waitForTimeout(600);
  await shot(page, "11-deeplink-fix-param");
  await ctx.close();
}
{
  const { ctx, page } = await open("en", "running");
  await page.locator('[data-check-id="cache.size"] [data-fix-id]').first().click();
  await page.waitForSelector('[data-testid="fix-plan"]');
  await page.waitForTimeout(600);
  await shot(page, "12-game-running-blocked");
  await ctx.close();
}
{
  const { ctx, page } = await open("ar", "scanned");
  await shot(page, "13-results-ar");
  await page.locator('[data-check-id="config.gta5_settings"] [data-fix-id]').first().click();
  await page.waitForSelector('[data-testid="fix-plan"]');
  await page.waitForTimeout(600);
  await shot(page, "14-fix-confirm-ar");
  await ctx.close();
}
{
  const { ctx, page } = await open("ar", null);
  await shot(page, "15-idle-ar");
  await ctx.close();
}
{
  const { ctx, page } = await open("en", "clean");
  await shot(page, "16-all-clear");
  await ctx.close();
}
await browser.close();
if (errors.length) {
  console.log("PAGE ERRORS:\n" + errors.join("\n"));
  process.exitCode = 1;
}
