// Quick screenshot of one route: node scripts/peek.mjs <hash-route> <out.png> [lang]
import { chromium } from "playwright";
const [route = "/", out = "peek.png", lang = "en"] = process.argv.slice(2);
const browser = await chromium.launch({ channel: "msedge" });
const page = await browser.newPage({ viewport: { width: 1280, height: 760 } });
const errors = [];
page.on("pageerror", (e) => errors.push(String(e)));
page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
await page.addInitScript((lang) => {
  localStorage.setItem("l911.prefs", JSON.stringify({ state: { language: lang, accent: "siren", selectedServerKey: null, profileByServer: {} }, version: 1 }));
}, lang);
await page.goto(`http://localhost:5173/#${route}`);
await page.waitForTimeout(1500);
await page.screenshot({ path: out });
console.log(errors.length ? errors.join("\n") : "no errors");
await browser.close();
