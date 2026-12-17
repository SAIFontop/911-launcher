// Captures the ui-shell review screenshots at 1280×760 against the Vite dev server.
// Usage: pnpm dev (in another shell), then `node scripts/screens.mjs [outDir]`.
// Uses the system Edge (same engine as WebView2).
import { mkdirSync } from "node:fs";
import { resolve } from "node:path";
import { chromium } from "playwright";

const BASE = process.env.UI_URL ?? "http://localhost:5173";
const OUT = resolve(process.argv[2] ?? "../docs/screens/ui-shell");
mkdirSync(OUT, { recursive: true });

const browser = await chromium.launch({ channel: "msedge" });
const errors = [];

async function open(lang = "en", route = "/") {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 760 }, deviceScaleFactor: 1 });
  await ctx.addInitScript((lang) => {
    if (!sessionStorage.getItem("seeded")) {
      sessionStorage.setItem("seeded", "1");
      localStorage.setItem(
        "l911.prefs",
        JSON.stringify({ state: { language: lang, accent: "siren", selectedServerKey: null, profileByServer: {} }, version: 1 }),
      );
    }
  }, lang);
  const page = await ctx.newPage();
  page.on("pageerror", (e) => errors.push(`${route}: ${e}`));
  page.on("console", (m) => m.type() === "error" && errors.push(`${route}: ${m.text()}`));
  await page.goto(`${BASE}/#${route}`);
  await page.waitForTimeout(1400);
  return { ctx, page };
}

const shot = async (page, name) => {
  await page.screenshot({ path: `${OUT}/${name}.png` });
  console.log("saved", name);
};

// 1. Play — every PLAY state
{
  const { ctx, page } = await open("en", "/");
  await shot(page, "01-play-ready");
  await page.click('[data-play-state="ready"]');
  for (const [state, name] of [
    ["checking", "02-play-checking"],
    ["applying", "03-play-applying"],
    ["launching", "04-play-launching"],
  ]) {
    await page.waitForSelector(`[data-play-state="${state}"]`);
    await page.waitForTimeout(450);
    await shot(page, name);
  }
  await page.waitForSelector('[data-play-state="running"]', { timeout: 15000 });
  await page.waitForTimeout(2300);
  await shot(page, "05-play-running");

  // READY line → details drawer
  await page.getByRole("button", { name: /VRAM/ }).click();
  await page.waitForTimeout(600);
  await shot(page, "06-play-ready-drawer");
  await page.keyboard.press("Escape");
  await page.waitForTimeout(400);

  // Game exits → temporary changes restored (mock-only menu item)
  await page.getByRole("button", { name: "More" }).click();
  await page.getByRole("menuitem", { name: "Simulate game exit" }).click();
  await page.waitForSelector('[data-play-state="ready"]');

  // Switch server via favorites
  await page.getByRole("button", { name: /Desert Line/i }).first().click();
  await page.waitForTimeout(1100);
  await shot(page, "07-play-server-switch");

  // Command palette
  await page.keyboard.press("Control+K");
  await page.waitForTimeout(500);
  await shot(page, "08-command-palette");
  await page.keyboard.type("cro");
  await page.waitForTimeout(300);
  await shot(page, "09-command-palette-search");
  await page.keyboard.press("Escape");
  await page.waitForTimeout(300);

  // Notifications
  await page.getByRole("button", { name: "Notifications" }).click();
  await page.waitForTimeout(500);
  await shot(page, "10-notifications");
  await ctx.close();
}

// 2. Placeholder page
{
  const { ctx, page } = await open("en", "/servers");
  await shot(page, "11-placeholder-servers");
  await ctx.close();
}

// 3. Settings (EN, appearance) and Arabic RTL
{
  const { ctx, page } = await open("en", "/settings");
  await page.getByRole("button", { name: "Appearance" }).click();
  await page.waitForTimeout(400);
  await shot(page, "12-settings-appearance");
  await ctx.close();
}
{
  const { ctx, page } = await open("ar", "/settings");
  await shot(page, "13-settings-ar-rtl");
  await page.goto(`${BASE}/#/`);
  await page.waitForTimeout(1400);
  await shot(page, "14-play-ar-rtl");
  await ctx.close();
}

// 4. Design gallery (scrolled in viewport-sized steps)
{
  const { ctx, page } = await open("en", "/design");
  await page.waitForTimeout(800);
  const scroller = page.locator("main .overflow-y-auto").first();
  const total = await scroller.evaluate((el) => el.scrollHeight);
  let i = 1;
  for (let y = 0; y < total; y += 680) {
    await scroller.evaluate((el, y) => (el.scrollTop = y), y);
    await page.waitForTimeout(350);
    await shot(page, `20-design-gallery-${String(i++).padStart(2, "0")}`);
  }
  await ctx.close();
}

await browser.close();
if (errors.length) {
  console.error("Console errors:\n" + errors.join("\n"));
  process.exitCode = 1;
}
