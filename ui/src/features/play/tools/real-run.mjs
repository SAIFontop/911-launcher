// Real-app run of the shared paths (Play READY, PLAY â†’ preflight â†’ cancel / confirm, notifications).
//
// 1. Start the app in debug with a dry launcher and CDP (PowerShell, repo root):
//      $env:L911_DRY_LAUNCH = "1"   # debug builds only: the launch step never starts FiveM
//      $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9387"
//      pnpm tauri dev --no-watch --config '{"build":{"devUrl":"http://localhost:5287","beforeDevCommand":"pnpm --dir ui dev --port 5287 --strictPort"}}'
// 2. node ui/src/features/play/tools/real-run.mjs <step> [outDir]
//      steps: ready | play | cancel | confirm | notify
//
// Prints every `preflight://step` (backend ids) and every UI step change it saw, as JSON lines.
import { chromium } from "playwright";
import { mkdirSync } from "node:fs";
import { join } from "node:path";

const [step = "ready", outDir = "docs/screens/integration"] = process.argv.slice(2);
mkdirSync(outDir, { recursive: true });
const browser = await chromium.connectOverCDP("http://127.0.0.1:9387");
const page = browser.contexts().flatMap((c) => c.pages()).find((p) => p.url().includes("localhost:5287"));
if (!page) throw new Error("app page not found on CDP 9387");
const shot = async (name) => {
  await page.mouse.move(700, 250); // no stray hover tooltips
  await page.screenshot({ path: join(outDir, name), scale: "css" });
  console.log(JSON.stringify({ shot: name }));
};

/** Records backend steps and UI steps inside the page (same module instances as the app). */
async function startRecorder() {
  await page.evaluate(async () => {
    const src = await (await fetch("/src/lib/ipc/core.gen.ts")).text();
    const eventUrl = src.match(/from\s+"([^"]*tauri-apps_api_event[^"]*)"/)?.[1];
    const { listen } = await import(/* @vite-ignore */ eventUrl);
    const usePlaySession = window.__l911PlaySession; // the app's own store (dev builds)
    const t0 = performance.now();
    const log = (window.__l911log = []);
    const at = () => Math.round(performance.now() - t0);
    window.__l911un = [
      await listen("preflight://step", (e) => log.push({ at: at(), backend: e.payload.step, status: e.payload.status, detail: e.payload.detail ?? null })),
      await listen("l911://event", (e) => {
        if (["GameStarted", "GameExited", "JoinRequested"].includes(e.payload.type)) log.push({ at: at(), event: e.payload.type, data: e.payload.data });
      }),
    ];
    let prev = usePlaySession.getState().state;
    window.__l911unsub = usePlaySession.subscribe((s) => {
      const st = s.state;
      for (const [k, v] of Object.entries(st.steps)) if (prev.steps[k] !== v) log.push({ at: at(), ui: k, status: v });
      if (prev.phase !== st.phase) log.push({ at: at(), phase: st.phase });
      if (prev.confirm !== st.confirm) log.push({ at: at(), confirm: st.confirm });
      prev = st;
    });
  });
}
const dumpLog = async () => {
  const log = await page.evaluate(() => window.__l911log ?? []);
  for (const l of log) console.log(JSON.stringify(l));
  return log;
};
const playButton = () => page.locator('button[data-play-state="ready"]').first();
const waitPhase = (phase, timeout = 30_000) =>
  page.waitForFunction((p) => window.__l911PlaySession.getState().state.phase === p, phase, { timeout });

await page.evaluate(() => (location.hash = "#/"));
await page.waitForSelector('[data-page="play"]');
await page.waitForTimeout(2500); // READY lines load

if (step === "ready") {
  await shot("01-ready.png");
  // Open a dimmed line to show why it has no value.
  await page.locator('[data-page="play"] section.glass li button').nth(1).click();
  await page.waitForTimeout(600);
  await shot("02-ready-mods-unavailable.png");
  await page.keyboard.press("Escape");
} else if (step === "play") {
  // Full run with the dry launcher: every real step, launch refused, everything rolled back.
  await startRecorder();
  await playButton().click();
  await page.waitForTimeout(120);
  await shot("03-preflight-running.png");
  await waitPhase("ready");
  await page.waitForTimeout(400);
  await shot("04-preflight-stopped-dry-launch.png");
  await dumpLog();
} else if (step === "cancel") {
  await startRecorder();
  await playButton().click();
  // Cancel while the server step runs (network), so the request really goes through core.
  await page.waitForFunction(() => (window.__l911log ?? []).some((l) => l.backend === "servers.status" && l.status === "running"));
  await shot("05-cancel-during-server-step.png");
  // Same path as the "Cancel launch" menu item.
  await page.evaluate(() => window.__l911PlaySession.getState().cancel());
  await waitPhase("ready");
  await page.waitForTimeout(400);
  await dumpLog();
} else if (step === "confirm") {
  // Needs a process named FiveM.exe running (the GameWatcher's launcher check).
  await startRecorder();
  await playButton().click();
  await page.waitForSelector('[role="dialog"]', { timeout: 15_000 });
  await page.waitForTimeout(400);
  await shot("06-confirm-game-running.png");
  // [3] = "join": join from the running game (file steps skipped); default: Cancel.
  const join = process.argv[4] === "join";
  await page.locator('[role="dialog"] button', { hasText: join ? /^(Join from the game|ط§ط¯ط®ظ„ ظ…ظ† ط§ظ„ظ„ط¹ط¨ط©)$/ : /^(Cancel|ط¥ظ„ط؛ط§ط،)$/ }).last().click();
  await waitPhase("ready");
  await page.waitForTimeout(300);
  await dumpLog();
} else if (step === "notify") {
  // Core-shaped events on the app's own event bus (same payloads as servers' Notify / crash).
  await page.evaluate(async () => {
    const src = await (await fetch("/src/lib/ipc/core.gen.ts")).text();
    const { emit } = await import(/* @vite-ignore */ src.match(/from\s+"([^"]*tauri-apps_api_event[^"]*)"/)[1]);
    const keyEl = await (await import("/src/features/servers/ipc.gen.ts")).commands.list("", { hide_empty: true }, "players", { offset: 0, limit: 2 });
    const [a, b] = keyEl.rows;
    const name = (r) => r.project_name || r.name_plain;
    const send = (type, data) => emit("l911://event", { type, data });
    await send("Notify", { level: "info", title: "server_change", message: JSON.stringify({ key: a.key, name: name(a), changes: [{ field: "pure_level", old: "1", new: "2" }] }) });
    await send("Notify", { level: "info", title: "server_change", message: JSON.stringify({ key: b.key, name: name(b), changes: [{ field: "enforce_build", old: "3095", new: "3258" }] }) });
    await send("Notify", { level: "info", title: "slot_free", message: JSON.stringify({ key: b.key, state: "joined" }) });
    await send("CrashDetected", { crash_id: "does-not-exist", signature: "x", summary: "GPU driver stopped", confidence: "likely", at: Date.now() });
  });
  await page.waitForTimeout(1500);
  await page.locator("header button[aria-label]").filter({ has: page.locator("svg.lucide-bell") }).first().click();
  await page.waitForTimeout(600);
  await shot("07-notifications.png");
  await page.keyboard.press("Escape");
}
await page.evaluate(() => {
  window.__l911un?.forEach((u) => u());
  window.__l911unsub?.();
});
// Disconnect only: closing a CDP-attached browser could close the app window.
process.exit(0);
