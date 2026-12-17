// Real-app check of the Repair page: READ-ONLY. It opens Repair, waits for the start-up quick scan,
// runs a full scan, saves screenshots and prints every result line. It never presses a fix button.
//
// Start the app with a debugging port first, e.g. (repo root, Vite already serving ui/ on 5183):
//   WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9391 pnpm tauri dev --no-watch \
//     --config '{"identifier":"app.l911.launcher.repaircheck","build":{"devUrl":"http://localhost:5183","beforeDevCommand":""}}'
// then, from ui/: `node src/features/repair/real-scan.mjs [outDir] [cdpPort]`.
import { mkdirSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { chromium } from "playwright";

const OUT = resolve(process.argv[2] ?? "../docs/screens/repair");
const PORT = process.argv[3] ?? "9391";
mkdirSync(OUT, { recursive: true });

const browser = await chromium.connectOverCDP(`http://127.0.0.1:${PORT}`);
const page = browser.contexts().flatMap((c) => c.pages()).find((p) => !p.url().includes("overlay")) ?? browser.contexts()[0].pages()[0];
const errors = [];
page.on("pageerror", (e) => errors.push(String(e)));
page.on("console", (m) => m.type() === "error" && errors.push(m.text()));

await page.evaluate(() => (location.hash = "#/repair"));
await page.reload();
await page.waitForSelector('[data-testid="repair-main"]');
// Start-up quick scan (2 s after launch) or the hero when it has not run.
await page.waitForSelector('[data-testid="repair-results"], [data-testid="repair-hero"], [data-testid="scan-station"]', { timeout: 30_000 });
await page.waitForTimeout(2500);
await page.screenshot({ path: `${OUT}/20-real-startup-quick-scan.png` });

const dump = async () =>
  page.$$eval("[data-check-id]", (rows) =>
    rows.map((r) => `${r.getAttribute("data-severity")?.padEnd(7)} ${r.getAttribute("data-check-id")?.padEnd(26)} ${r.querySelector("button[aria-expanded], button:not([data-fix-id])")?.querySelector(":scope > span:last-child")?.textContent ?? ""}`),
  );

// Full scan: pick the tab, press the ring, wait until the ring is no longer busy.
await page.getByRole("tab", { name: /full|كامل/i }).click();
const t0 = Date.now();
await page.getByTestId("scan-ring").first().click();
await page.waitForTimeout(1200);
await page.screenshot({ path: `${OUT}/21-real-full-scan-running.png` });
await page.waitForFunction(() => !document.querySelector('[data-testid="scan-ring"][aria-busy="true"]'), null, { timeout: 330_000, polling: 500 });
const secs = ((Date.now() - t0) / 1000).toFixed(1);
await page.waitForTimeout(800);
const passed = page.getByRole("button", { name: /show passed|اعرض السليمة/i }).first();
if (await passed.count()) await passed.click();
await page.waitForTimeout(400);
await page.screenshot({ path: `${OUT}/22-real-full-scan-results.png` });
const lines = await dump();
const report = [`full scan finished in ${secs} s`, ...lines].join("\n");
writeFileSync(`${OUT}/real-scan.txt`, report + "\n");
console.log(report);
if (errors.length) console.log("PAGE ERRORS:\n" + errors.join("\n"));
await browser.close();
