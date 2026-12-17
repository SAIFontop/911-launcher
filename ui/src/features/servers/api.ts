/**
 * IPC access for the servers section. Commands come from the generated `ipc.gen.ts`;
 * this file only knows whether the app runs inside Tauri and which UI events the backend emits.
 */
import { isTauri } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export { commands } from "./ipc.gen";
export type * from "./ipc.gen";

/** True inside the desktop app; false in the plain Vite preview and in tests. */
export const hasBackend = (): boolean => {
  try {
    return isTauri();
  } catch {
    return false;
  }
};

/** Events emitted by `crates/l911-servers/src/service.rs`. */
export const SERVER_EVENTS = {
  updated: "servers://updated",
  favorites: "servers://favorites",
  queue: "servers://queue",
  connection: "servers://connection",
} as const;

export type ServerEvent = (typeof SERVER_EVENTS)[keyof typeof SERVER_EVENTS];

export function onServerEvent<T = unknown>(event: ServerEvent, cb: (payload: T) => void): Promise<UnlistenFn> {
  return listen<T>(event, (e) => cb(e.payload));
}
