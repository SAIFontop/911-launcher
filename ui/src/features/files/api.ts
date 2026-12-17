import { isTauri } from "@/app/window";
import { commands, type ErrorPayload } from "./ipc.gen";

/**
 * Everything the Files section asks the backend for. In the app this is the generated IPC
 * (`plugin:l911-files|…`); in a plain browser (Vite dev, screenshots) it is an in-memory mock
 * built from real file shapes (`mock.ts`), loaded on demand so it never ships in the app path.
 */
export type FilesApi = { [K in keyof typeof commands]: (...a: DropOptions<Parameters<(typeof commands)[K]>>) => ReturnType<(typeof commands)[K]> };
type DropOptions<P extends unknown[]> = P extends [...infer H, (infer _O)?] ? H : P;

let current: Promise<FilesApi> | null = null;

export function filesApi(): Promise<FilesApi> {
  current ??= isTauri() ? Promise.resolve(commands as unknown as FilesApi) : import("./mock").then((m) => m.createMockApi());
  return current;
}

/** Calls one command: `call("read", path)`. */
export async function call<K extends keyof FilesApi>(name: K, ...args: Parameters<FilesApi[K]>): Promise<Awaited<ReturnType<FilesApi[K]>>> {
  const api = await filesApi();
  return (api[name] as (...a: unknown[]) => Promise<Awaited<ReturnType<FilesApi[K]>>>)(...args);
}

export const isErrorPayload = (e: unknown): e is ErrorPayload =>
  typeof e === "object" && e !== null && "code" in e && typeof (e as { code: unknown }).code === "string";

export const errorCode = (e: unknown): string => (isErrorPayload(e) ? e.code : "unknown");

/** Query keys of the section. */
export const fkeys = {
  all: ["files"] as const,
  overview: ["files", "overview"] as const,
  tree: (root: string | null) => ["files", "tree", root ?? "<roots>"] as const,
  doc: (path: string) => ["files", "doc", path] as const,
  backups: (path: string | null) => ["files", "backups", path ?? "<all>"] as const,
  diff: (backup: string, path: string) => ["files", "diff", backup, path] as const,
  visual: (kind: string) => ["files", "visual", kind] as const,
  schema: ["files", "schema"] as const,
  rpf: (path: string) => ["files", "rpf", path] as const,
  rpfEntry: (path: string, entry: string) => ["files", "rpf-entry", path, entry] as const,
  watch: ["files", "watch"] as const,
};
