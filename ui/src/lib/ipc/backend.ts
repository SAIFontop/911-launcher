import { isTauri } from "@tauri-apps/api/core";

/** True inside the desktop app; false in the plain Vite preview and in unit tests. */
export function hasBackend(): boolean {
  try {
    return isTauri();
  } catch {
    return false;
  }
}

/** The `{ code, message_key, detail }` every command rejects with (SYSTEM.md 1.10). */
export interface IpcError {
  code: string;
  message_key: string;
  detail?: string | null;
}

export function asIpcError(e: unknown): IpcError {
  if (e && typeof e === "object" && "code" in e && typeof (e as IpcError).code === "string") {
    const x = e as IpcError;
    return { code: x.code, message_key: x.message_key ?? `errors.${x.code}`, detail: x.detail ?? null };
  }
  return { code: "core.other", message_key: "errors.core.other", detail: String(e) };
}
