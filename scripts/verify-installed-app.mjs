#!/usr/bin/env node
// Drives an INSTALLED 911 Launcher through WebView2's DevTools port (started by verify-install.ps1
// with WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=<port>):
//   - calls the app's own commands (app_info, app_gtaformats_ping, app_licenses, app_update_check)
//     to prove every bundled file resolves from the installed layout,
//   - takes the About screenshots (en + ar) into <outDir>.
// Never starts the elevated helper (presence + path only) and never touches FiveM or GTA files.
//
//   node scripts/verify-installed-app.mjs --port 9333 --out docs/screens/packaging --report <file.json> [--variant full]
import { mkdirSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const require = createRequire(join(ROOT, "ui", "package.json"));
const { chromium } = require("playwright");

const args = process.argv.slice(2);
const arg = (n, d) => {
  const i = args.indexOf(`--${n}`);
  return i >= 0 ? args[i + 1] : d;
};
const port = Number(arg("port", "9333"));
const outDir = resolve(ROOT, arg("out", "docs/screens/packaging"));
const reportPath = arg("report", null);
const variant = arg("variant", "full");
const suffix = variant === "full" ? "" : `-${variant}`;
mkdirSync(outDir, { recursive: true });

const report = { variant, checks: {}, errors: [] };
const fail = (name, detail) => {
  report.checks[name] = { ok: false, detail };
  console.log(`FAIL ${name}: ${typeof detail === "string" ? detail : JSON.stringify(detail)}`);
};
const pass = (name, detail) => {
  report.checks[name] = { ok: true, detail };
  console.log(`ok   ${name}: ${typeof detail === "string" ? detail : JSON.stringify(detail)}`);
};

let browser;
for (let i = 0; i < 60 && !browser; i++) {
  try {
    browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
  } catch {
    await new Promise((r) => setTimeout(r, 1000));
  }
}
if (!browser) throw new Error(`no WebView2 DevTools endpoint on port ${port}`);

let page;
for (let i = 0; i < 30 && !page; i++) {
  page = browser.contexts().flatMap((c) => c.pages()).find((p) => !p.url().includes("overlay"));
  if (!page) await new Promise((r) => setTimeout(r, 1000));
}
if (!page) throw new Error("main window page not found");
page.on("pageerror", (e) => report.errors.push(String(e)));
await page.waitForFunction(() => !!window.__TAURI_INTERNALS__, null, { timeout: 30_000 });
report.url = page.url();
const invoke = (cmd, a = {}) => page.evaluate(([c, x]) => window.__TAURI_INTERNALS__.invoke(c, x), [cmd, a]);

// 1. Build + components from the installed layout.
const info = await invoke("app_info");
report.app_info = info;
const byId = Object.fromEntries(info.components.map((c) => [c.id, c]));
const norm = (p) => p?.replace(/^\\\\\?\\(?!UNC\\)/, "").toLowerCase();
const exeDir = norm(info.resource_dir);
const inInstall = (p) => !!p && !!exeDir && norm(p).startsWith(exeDir);
if (info.resource_dir?.startsWith("\\\\?\\")) fail("paths.display", `verbatim prefix shown to users: ${info.resource_dir}`);
info.build.profile === "release" ? pass("build.release", `${info.build.version} ${info.build.commit} ${info.build.build_date} ${info.build.variant}`) : fail("build.release", info.build);
info.build.variant === variant ? pass("build.variant", variant) : fail("build.variant", info.build.variant);
byId.helper?.state === "present" && inInstall(byId.helper.path) ? pass("helper.present", `${byId.helper.path} (presence only — elevated start NOT exercised)`) : fail("helper.present", byId.helper);
byId.presentmon?.state === "present" && inInstall(byId.presentmon.path) ? pass("presentmon.pinned", byId.presentmon.path) : fail("presentmon.pinned", byId.presentmon);
if (variant === "full") {
  byId.gtaformats?.state === "present" && inInstall(byId.gtaformats.path) ? pass("gtaformats.present", byId.gtaformats.path) : fail("gtaformats.present", byId.gtaformats);
  try {
    const t0 = Date.now();
    const ping = await invoke("app_gtaformats_ping");
    report.gtaformats_ping = ping;
    ping.protocol === 1 && inInstall(ping.exe) ? pass("gtaformats.ping", `protocol ${ping.protocol}, v${ping.version}, codewalker ${ping.codewalker}, ${Date.now() - t0} ms cold`) : fail("gtaformats.ping", ping);
  } catch (e) {
    fail("gtaformats.ping", e);
  }
} else {
  byId.gtaformats?.state === "excluded" ? pass("gtaformats.excluded", "not bundled; reported as excluded") : fail("gtaformats.excluded", byId.gtaformats);
  // Read the IPC error payload inside the page (a rejected evaluate loses its fields).
  const r = await page.evaluate(() =>
    window.__TAURI_INTERNALS__.invoke("app_gtaformats_ping").then(
      (ok) => ({ ok }),
      (err) => ({ err }),
    ),
  );
  r.err?.code === "files.sidecar_missing" ? pass("gtaformats.ping_refused", r.err.code) : fail("gtaformats.ping_refused", r);
}

// 2. Licence list shipped as a resource.
try {
  const lic = await invoke("app_licenses");
  const n = (eco) => lic.packages.filter((p) => p.ecosystem === eco).length;
  report.licenses = { generated: lic.generated, total: lic.packages.length, rust: n("rust"), npm: n("npm"), dotnet: n("dotnet") };
  lic.packages.length > 100 ? pass("licenses.resource", report.licenses) : fail("licenses.resource", report.licenses);
} catch (e) {
  fail("licenses.resource", e);
}

// 3. Update check against the placeholder endpoint: must answer "unreachable", not throw.
try {
  const u = await invoke("app_update_check");
  report.update = u;
  u.state === "unreachable" ? pass("update.unreachable", u.detail) : fail("update.unreachable", u);
} catch (e) {
  fail("update.unreachable", e);
}

// 4. Screenshots of the About page (the window is 1280×760 by default).
async function setLanguage(lang) {
  const app = await invoke("core_settings_get", { section: "app" });
  await invoke("core_settings_set", { section: "app", value: { ...app, language: lang } });
  await page.evaluate((l) => {
    const raw = localStorage.getItem("l911.prefs");
    const prefs = raw ? JSON.parse(raw) : { state: {}, version: 1 };
    prefs.state = { ...prefs.state, language: l };
    localStorage.setItem("l911.prefs", JSON.stringify(prefs));
  }, lang);
  await page.reload();
  await page.waitForFunction(() => !!window.__TAURI_INTERNALS__);
}
async function shots(lang) {
  await setLanguage(lang);
  await page.evaluate(() => (location.hash = "#/about"));
  await page.waitForSelector('[data-testid="about-oss-total"]', { timeout: 20_000 });
  await page.waitForTimeout(900);
  if (lang === "en" && variant === "full") {
    await page.click('[data-testid="about-update-check"]');
    await page.waitForFunction(() => !document.querySelector('[data-testid="about-update-state"]')?.closest("[data-testid=about-update]")?.textContent?.includes("Checking"), null, { timeout: 30_000 });
    await page.waitForTimeout(400);
  }
  await page.screenshot({ path: join(outDir, `about-${lang}${suffix}.png`) });
  await page.evaluate(() => document.querySelector('[data-testid="about-page"]')?.scrollTo({ top: 10_000 }));
  await page.waitForTimeout(500);
  await page.screenshot({ path: join(outDir, `about-${lang}-credits${suffix}.png`) });
  if (lang === "en") {
    await page.click('[data-testid="about-oss-all"]');
    await page.waitForSelector('[data-testid="about-licenses-list"]');
    await page.waitForTimeout(600);
    await page.screenshot({ path: join(outDir, `about-${lang}-licences${suffix}.png`) });
    await page.keyboard.press("Escape");
    await page.waitForTimeout(400);
  }
  console.log(`saved about-${lang}*${suffix}.png`);
}
// The WebView2 profile (localStorage) is the real per-user one Tauri picks for this identifier, shared
// with dev runs: put the UI prefs back exactly as found.
const before = (await invoke("core_settings_get", { section: "app" })).language;
const prefsBefore = await page.evaluate(() => localStorage.getItem("l911.prefs"));
try {
  await shots("en");
  await shots("ar");
} finally {
  await setLanguage(before ?? "ar");
  await page.evaluate((raw) => (raw === null ? localStorage.removeItem("l911.prefs") : localStorage.setItem("l911.prefs", raw)), prefsBefore);
}

report.ok = Object.values(report.checks).every((c) => c.ok) && report.errors.length === 0;
if (reportPath) writeFileSync(reportPath, JSON.stringify(report, null, 2));
console.log(report.ok ? "ALL CHECKS PASSED" : "SOME CHECKS FAILED");
await browser.close().catch(() => {});
process.exit(report.ok ? 0 : 1);
