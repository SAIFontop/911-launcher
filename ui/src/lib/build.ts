import { useQuery } from "@tanstack/react-query";
import { commands, type AppInfo, type ComponentInfo, type ComponentState, type ThirdPartyLicenses, type UpdateStatus } from "@/lib/ipc/core.gen";
import { hasBackend } from "@/lib/ipc/backend";

/**
 * Build identity and bundled components (`app_info`, src-tauri/src/about.rs). Shared: the About page
 * shows it; the files section uses it to say "not included in this build" instead of a raw error.
 * Without the desktop backend (Vite preview, tests) a full release build is simulated.
 */
export const MOCK_APP_INFO: AppInfo = {
  build: {
    version: "0.1.0",
    commit: "preview",
    build_date: "2026-12-17",
    profile: "release",
    variant: "full",
    target: "x86_64-pc-windows-msvc",
    tauri: "2.13.1",
  },
  components: [
    { id: "helper", state: "present", path: "C:\\911 Launcher\\l911-helper.exe" },
    { id: "presentmon", state: "present", path: "C:\\911 Launcher\\presentmon\\PresentMon-2.6.1-x64.exe" },
    { id: "gtaformats", state: "present", path: "C:\\911 Launcher\\gtaformats.exe" },
  ],
  resource_dir: "C:\\911 Launcher",
};

export const MOCK_LICENSES: ThirdPartyLicenses = {
  generated: "2026-12-17",
  packages: [
    { name: "tauri", version: "2.13.1", license: "Apache-2.0 OR MIT", ecosystem: "rust", repository: "https://github.com/tauri-apps/tauri" },
    { name: "serde", version: "1.0.228", license: "MIT OR Apache-2.0", ecosystem: "rust", repository: "https://github.com/serde-rs/serde" },
    { name: "tokio", version: "1.48.0", license: "MIT", ecosystem: "rust", repository: "https://github.com/tokio-rs/tokio" },
    { name: "rusqlite", version: "0.37.0", license: "MIT", ecosystem: "rust", repository: "https://github.com/rusqlite/rusqlite" },
    { name: "webpki-roots", version: "1.0.4", license: "CDLA-Permissive-2.0", ecosystem: "rust", repository: null },
    { name: "react", version: "19.3.1", license: "MIT", ecosystem: "npm", repository: "https://react.dev/" },
    { name: "i18next", version: "27.2.13", license: "MIT", ecosystem: "npm", repository: "https://www.i18next.com" },
    { name: "@fontsource/inter", version: "5.3.2", license: "OFL-1.1", ecosystem: "npm", repository: "https://fontsource.org/fonts/inter" },
    { name: "lucide-react", version: "1.92.0", license: "ISC", ecosystem: "npm", repository: "https://lucide.dev" },
    { name: "SharpDX.Mathematics", version: "4.2.0", license: "MIT", ecosystem: "dotnet", repository: "https://github.com/sharpdx/SharpDX" },
    { name: ".NET Runtime (Microsoft.NETCore.App)", version: "10.0.10", license: "MIT", ecosystem: "dotnet", repository: "https://github.com/dotnet/runtime" },
  ],
};

export const appKeys = {
  info: ["app", "info"] as const,
  licenses: ["app", "licenses"] as const,
  update: ["app", "update"] as const,
};

export function useAppInfo() {
  return useQuery({
    queryKey: appKeys.info,
    queryFn: () => (hasBackend() ? commands.appInfo() : Promise.resolve(MOCK_APP_INFO)),
    staleTime: 60_000,
  });
}

export function useLicenses() {
  return useQuery({
    queryKey: appKeys.licenses,
    queryFn: () => (hasBackend() ? commands.appLicenses() : Promise.resolve(MOCK_LICENSES)),
    staleTime: Infinity,
    retry: false,
  });
}

export async function checkForUpdate(): Promise<UpdateStatus> {
  if (hasBackend()) return commands.appUpdateCheck();
  await new Promise((r) => setTimeout(r, 600));
  return { state: "unreachable", current: MOCK_APP_INFO.build.version, version: null, date: null, notes: null, detail: "preview: no backend", checked_at: Date.now() };
}

export function component(info: AppInfo | undefined, id: ComponentInfo["id"]): ComponentInfo | undefined {
  return info?.components.find((c) => c.id === id);
}

/** gtaformats usable: bundled (full build) or placed by the user next to the app. */
export function gtaformatsUsable(state: ComponentState | undefined): boolean {
  return state === "present" || state === "user_supplied";
}

/** `excluded` (distributable build), `missing` (full build, file gone) or `null` when usable / unknown. */
export function useGtaformatsUnavailable(): "excluded" | "missing" | null {
  const { data } = useAppInfo();
  const s = component(data, "gtaformats")?.state;
  if (!s || gtaformatsUsable(s)) return null;
  return s === "excluded" ? "excluded" : "missing";
}
