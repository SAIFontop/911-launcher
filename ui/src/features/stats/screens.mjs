// Stats screenshots at 1280×760 against the Vite dev server. The data is the demo fixture
// (`demo.gen.json`, synthetic events through the real recorder) or the empty state.
// From ui/: `pnpm dev`, then `node src/features/stats/screens.mjs [outDir] [baseUrl]`. Uses the system Edge.
import { mkdirSync } from "node:fs";
import { resolve } from "node:path";
import { chromium } from "playwright";

const OUT = resolve(process.argv[2] ?? "../docs/screens/stats");
const BASE = process.argv[3] ?? process.env.UI_URL ?? "http://localhost:5173";
mkdirSync(OUT, { recursive: true });
const browser = await chromium.launch({ channel: "msedge" });
const errors = [];

async function open(lang, { mock = null, range = "month" } = {}) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 760 }, deviceScaleFactor: 1, timezoneId: "Asia/Riyadh" });
  await ctx.addInitScript(
    ([lang, mock, range]) => {
      localStorage.setItem(
        "l911.prefs",
        JSON.stringify({ state: { language: lang, accent: "siren", selectedServerKey: null, profileByServer: {} }, version: 1 }),
      );
      if (mock) localStorage.setItem("l911.stats.mock", mock);
      else localStorage.removeItem("l911.stats.mock");
      localStorage.setItem("l911.stats.range", range);
    },
    [lang, mock, range],
  );
  const page = await ctx.newPage();
  page.on("pageerror", (e) => errors.push(`${lang}: ${e}`));
  page.on("console", (m) => m.type() === "error" && errors.push(`${lang}: ${m.text()}`));
  await page.goto(`${BASE}/#/stats`);
  await page.waitForTimeout(1600);
  return { ctx, page };
}
const shot = async (page, name) => {
  await page.screenshot({ path: `${OUT}/${name}.png` });
  console.log("saved", name);
};
const scroll = async (page, y) => {
  await page.locator('[data-testid="stats-scroll"]').evaluate((el, y) => el.scrollTo(0, y), y);
  await page.waitForTimeout(400);
};

{
  const { ctx, page } = await open("en");
  await shot(page, "01-overview");
  // Hover a bar of the play-time chart: readout in the panel header.
  const chart = page.locator('[data-testid="stats-playtime"] .u-over');
  const box = await chart.boundingBox();
  if (box) {
    await page.mouse.move(box.x + box.width * 0.72, box.y + box.height * 0.6);
    await page.waitForTimeout(300);
  }
  await shot(page, "02-overview-hover");
  await page.mouse.move(1270, 400);
  await scroll(page, 400);
  await shot(page, "03-trend-crashes");
  await page.locator('[data-testid="stats-crashes"]').getByRole("tab").nth(2).click();
  await page.waitForTimeout(300);
  await shot(page, "04-crashes-by-mod");
  await scroll(page, 2000);
  await shot(page, "05-sessions");
  await page.locator('[data-testid="stats-menu"]').click();
  await page.waitForTimeout(350);
  await shot(page, "06-menu");
  await page.getByRole("menuitem").nth(2).click();
  await page.waitForSelector('[data-testid="stats-events"]');
  await page.waitForTimeout(700);
  await shot(page, "07-event-log");
  await page.keyboard.press("Escape");
  await page.waitForTimeout(500);
  await page.locator('[data-testid="stats-menu"]').click();
  await page.waitForTimeout(300);
  await page.getByRole("menuitem").nth(3).click();
  await page.waitForTimeout(500);
  await shot(page, "08-clear-confirm");
  await page.locator('[data-testid="stats-clear-confirm"]').click();
  await page.waitForTimeout(1200);
  await shot(page, "09-after-clear");
  await ctx.close();
}
{
  const { ctx, page } = await open("en", { range: "all" });
  await shot(page, "10-all-time-weeks");
  await ctx.close();
}
{
  const { ctx, page } = await open("ar");
  await shot(page, "11-overview-ar");
  await scroll(page, 400);
  await shot(page, "12-trend-crashes-ar");
  await scroll(page, 2000);
  await shot(page, "13-sessions-ar");
  await ctx.close();
}
{
  const { ctx, page } = await open("en", { mock: "empty" });
  await shot(page, "14-empty");
  await ctx.close();
}
{
  const { ctx, page } = await open("ar", { mock: "empty" });
  await shot(page, "15-empty-ar");
  await ctx.close();
}
await browser.close();
if (errors.length) {
  console.log("PAGE ERRORS:\n" + errors.join("\n"));
  process.exitCode = 1;
}
