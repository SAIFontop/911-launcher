// Review screenshots of the Files section at 1280×760 (Edge = WebView2's engine), against the
// browser mock (features/files/mock.ts). Usage, from ui/:
//   npx vite --port 5183 --strictPort        (another shell)
//   node src/features/files/scripts/screens.mjs [outDir]
import { mkdirSync } from "node:fs";
import { resolve } from "node:path";
import { chromium } from "playwright";

const BASE = process.env.UI_URL ?? "http://localhost:5183";
const OUT = resolve(process.argv[2] ?? "../docs/screens/files");
mkdirSync(OUT, { recursive: true });

const browser = await chromium.launch({ channel: "msedge" });
const errors = [];

async function open(lang = "en") {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 760 }, deviceScaleFactor: 1 });
  await ctx.addInitScript((lang) => {
    localStorage.setItem("l911.prefs", JSON.stringify({ state: { language: lang, accent: "siren", selectedServerKey: null, profileByServer: {} }, version: 1 }));
  }, lang);
  const page = await ctx.newPage();
  page.on("pageerror", (e) => errors.push(`${lang}: ${e}`));
  page.on("console", (m) => m.type() === "error" && errors.push(`${lang}: ${m.text()}`));
  await page.goto(`${BASE}/#/files`);
  await page.waitForSelector('[role="tree"]');
  await page.waitForTimeout(900);
  return { ctx, page };
}

const shot = async (page, name) => {
  await page.mouse.move(1270, 750);
  await page.waitForTimeout(350);
  await page.screenshot({ path: `${OUT}/${name}.png` });
  console.log("saved", name);
};

const node = (page, path) => page.locator(`[role="treeitem"][data-path="${path.replace(/\\/g, "\\\\")}"]`);
const APP = "C:\\Users\\Player\\AppData\\Local\\FiveM\\FiveM.app";
const GTA = "C:\\Program Files\\Rockstar Games\\Grand Theft Auto V Legacy";

async function openPath(page, dirs, file) {
  for (const d of dirs) {
    await node(page, d).click();
    await page.waitForTimeout(250);
  }
  await node(page, file).click();
}

const waitEditor = (page) => page.waitForSelector('[data-testid="code-editor"] .view-lines', { timeout: 15000 }).then(() => page.waitForTimeout(700));

// ---------------------------------------------------------------- English
{
  const { ctx, page } = await open("en");

  // First run: baseline question
  await page.getByRole("button", { name: "Yes, it's clean" }).waitFor();
  await shot(page, "00-baseline-prompt");
  await page.getByRole("button", { name: "Yes, it's clean" }).click();
  await page.waitForTimeout(1200);

  // Tree + editor
  const data = `${APP}\\citizen\\common\\data`;
  await openPath(page, [APP, `${APP}\\citizen`, `${APP}\\citizen\\common`, data], `${data}\\gameconfig.xml`);
  await waitEditor(page);
  await page.waitForTimeout(4200); // let the "Baseline saved" toast leave
  await shot(page, "01-tree-editor");

  // Validation error: break a tag on line 7
  await page.locator('[data-testid="code-editor"] .view-lines').click();
  await page.keyboard.press("Control+Home");
  for (let i = 0; i < 6; i++) await page.keyboard.press("ArrowDown");
  await page.keyboard.press("End");
  await page.keyboard.press("Backspace");
  await page.keyboard.press("Backspace");
  await page.keyboard.type(">");
  await page.waitForSelector('[data-testid="error-strip"]', { timeout: 5000 });
  await page.waitForTimeout(500);
  await page.locator('[data-testid="problems-toggle"]').click();
  await page.waitForTimeout(400);
  await shot(page, "02-validation-error");
  await page.locator('[data-testid="save"]').click();
  await page.waitForTimeout(500);
  await shot(page, "03-save-blocked");
  await page.keyboard.press("Escape");
  await page.waitForTimeout(300);
  await page.locator('[data-testid="code-editor"] .view-lines').click();
  for (let i = 0; i < 3; i++) await page.keyboard.press("Control+Z");
  await page.waitForTimeout(600);

  // Diff against a backup
  await page.locator('[data-testid="backup-item"]').first().click();
  await page.waitForSelector('[data-testid="diff-editor"] .view-lines', { timeout: 15000 });
  await page.waitForTimeout(1200);
  await shot(page, "04-diff");
  await page.getByRole("button", { name: "Restore" }).click();
  await page.waitForTimeout(500);
  await shot(page, "05-restore-confirm");
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Close compare" }).click();

  // Activity
  await page.getByRole("tab", { name: "Activity" }).click();
  await page.waitForTimeout(500);
  await shot(page, "06-activity");

  // Visual editor: gta5_settings
  await page.locator('[data-testid="visual-menu"]').click();
  await page.getByRole("menuitem", { name: "Graphics settings" }).click();
  await page.waitForSelector('[data-testid="visual-body"]');
  await page.waitForTimeout(700);
  await shot(page, "07-visual-gta5-settings");
  await page.locator("nav button", { hasText: "Distance" }).first().click().catch(() => {});
  await page.waitForTimeout(300);
  const lod = page.getByRole("textbox", { name: "Distance scaling", exact: true });
  await lod.fill("0.6");
  await lod.press("Enter");
  const ped = page.getByRole("textbox", { name: "Population density", exact: true });
  await ped.fill("0.45");
  await ped.press("Enter");
  await page.waitForTimeout(500);
  await shot(page, "08-visual-gta5-changed");
  await page.getByRole("button", { name: "Discard" }).click();
  await page.keyboard.press("Escape");
  await page.waitForTimeout(400);

  // Visual editor: visualsettings
  await page.locator('[data-testid="visual-menu"]').click();
  await page.getByRole("menuitem", { name: "Visual settings" }).click();
  await page.waitForSelector('[data-testid="visual-body"]');
  await page.waitForTimeout(900);
  await shot(page, "09-visual-visualsettings");
  await page.getByRole("textbox", { name: "Search settings" }).fill("headlight");
  await page.waitForTimeout(600);
  const first = page.locator('[data-testid="visual-body"] input').first();
  await first.fill("9");
  await first.press("Enter");
  await page.waitForTimeout(500);
  await shot(page, "10-visual-visualsettings-search");
  await page.getByRole("button", { name: "Discard" }).click();
  await page.keyboard.press("Escape");
  await page.waitForTimeout(400);

  // RPF browser
  await openPath(page, [GTA, `${GTA}\\update`], `${GTA}\\update\\update.rpf`);
  await page.waitForSelector('[data-testid="rpf-browser"] [class*="grid-cols"] button', { timeout: 10000 });
  await page.waitForTimeout(600);
  await shot(page, "11-rpf-browser");
  await page.getByRole("button", { name: /visualsettings\.dat/ }).first().click();
  await waitEditor(page);
  await shot(page, "12-rpf-entry-readonly");
  await ctx.close();
}

// ---------------------------------------------------------------- Arabic (RTL)
{
  const { ctx, page } = await open("ar");
  await page.getByRole("button", { name: "مو الحين" }).click();
  await page.waitForTimeout(400);
  await openPath(page, [`C:\\Users\\Player\\AppData\\Roaming\\CitizenFX`], `C:\\Users\\Player\\AppData\\Roaming\\CitizenFX\\fivem.cfg`);
  await waitEditor(page);
  await shot(page, "13-ar-tree-editor");
  await page.locator('[data-testid="visual-menu"]').click();
  await page.getByRole("menuitem", { name: "إعدادات الرسوم" }).click();
  await page.waitForSelector('[data-testid="visual-body"]');
  await page.waitForTimeout(700);
  await shot(page, "14-ar-visual-gta5-settings");
  await ctx.close();
}

await browser.close();
if (errors.length) {
  console.error("page errors:\n" + errors.join("\n"));
  process.exitCode = 1;
}
