// Crash section screenshots at 1280×760 against the Vite dev server (synthetic mock data only).
// From ui/: `pnpm dev`, then `node src/features/crashes/screens.mjs [outDir] [baseUrl]`. Uses the system Edge.
import { mkdirSync } from "node:fs";
import { resolve } from "node:path";
import { chromium } from "playwright";
const OUT = resolve(process.argv[2] ?? "../docs/screens/crash");
const BASE = process.argv[3] ?? process.env.UI_URL ?? "http://localhost:5173";
mkdirSync(OUT, { recursive: true });
const browser = await chromium.launch({ channel: "msedge" });
const errors = [];

async function open(lang, mock) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 760 }, deviceScaleFactor: 1 });
  await ctx.addInitScript(
    ([lang, mock]) => {
      localStorage.setItem(
        "l911.prefs",
        JSON.stringify({ state: { language: lang, accent: "siren", selectedServerKey: null, profileByServer: {} }, version: 1 }),
      );
      if (mock) localStorage.setItem("l911.crashes.mock", mock);
      else localStorage.removeItem("l911.crashes.mock");
    },
    [lang, mock],
  );
  const page = await ctx.newPage();
  page.on("pageerror", (e) => errors.push(`${lang}: ${e}`));
  page.on("console", (m) => m.type() === "error" && errors.push(`${lang}: ${m.text()}`));
  await page.goto(`${BASE}/#/crashes`);
  await page.waitForTimeout(1500);
  return { ctx, page };
}
const shot = async (page, name) => {
  await page.screenshot({ path: `${OUT}/${name}.png` });
  console.log("saved", name);
};
async function report(page, confidence, name, tab) {
  await page.locator(`[data-confidence="${confidence}"]`).first().click();
  await page.waitForSelector('[data-testid="crash-report"]');
  await page.waitForTimeout(700);
  if (tab) {
    await page.getByRole("tab").nth(tab).click();
    await page.waitForTimeout(350);
  }
  await shot(page, name);
  await page.keyboard.press("Escape");
  await page.waitForTimeout(500);
}

{
  const { ctx, page } = await open("en", null);
  await shot(page, "01-timeline");
  await report(page, "confirmed", "02-report-confirmed");
  await report(page, "likely", "03-report-likely");
  await report(page, "unknown", "04-report-unknown");
  await report(page, "confirmed", "05-report-details", 1);
  await report(page, "confirmed", "06-report-log", 2);
  // Export dialog with the dump opt-in warning
  await page.locator('[data-confidence="confirmed"]').first().click();
  await page.waitForSelector('[data-testid="crash-report"]');
  await page.waitForTimeout(600);
  await page.getByRole("button", { name: "Export" }).click();
  await page.waitForTimeout(400);
  await page.getByRole("switch").click();
  await page.waitForTimeout(300);
  await shot(page, "07-export-dump-warning");
  await ctx.close();
}
{
  const { ctx, page } = await open("ar", null);
  await shot(page, "08-timeline-ar");
  await report(page, "likely", "09-report-likely-ar");
  await ctx.close();
}
{
  const { ctx, page } = await open("en", "empty");
  await shot(page, "10-empty");
  await ctx.close();
}
await browser.close();
if (errors.length) {
  console.log("PAGE ERRORS:\n" + errors.join("\n"));
  process.exitCode = 1;
}
