import { getCurrentWindow } from "@tauri-apps/api/window";

/** True inside the Tauri webview; false in a plain browser (Vite dev / Playwright). */
export const isTauri = (): boolean => typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

const win = () => (isTauri() ? getCurrentWindow() : null);

/** Frameless window controls (DESIGN.md §7). No-ops outside Tauri. */
export const appWindow = {
  minimize: () => win()?.minimize(),
  toggleMaximize: () => win()?.toggleMaximize(),
  close: () => win()?.close(),
  isMaximized: async () => (await win()?.isMaximized()) ?? false,
  onResized: async (cb: () => void): Promise<() => void> => {
    const w = win();
    if (!w) return () => {};
    return w.onResized(cb);
  },
};
