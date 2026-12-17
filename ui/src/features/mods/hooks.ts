import { useEffect, useState } from "react";
import { toast } from "@/design";
import { errorCode, modsApi } from "./api";
import { tmx } from "./i18n";

/** Toast for a rejected command. */
export function showError(e: unknown) {
  const { code, detail } = errorCode(e);
  const key = `errors.${code.replace(/\./g, "_")}`;
  toast({ tone: "danger", title: tmx(key, { defaultValue: tmx("errors.unknown") }), description: detail ?? undefined });
}

/** Small async-resource hook with reload; reloads on `mods://changed` when `live`. */
export function useResource<T>(load: () => Promise<T>, deps: unknown[] = [], live = false) {
  const [data, setData] = useState<T | null>(null);
  const [version, setVersion] = useState(0);
  useEffect(() => {
    let alive = true;
    load()
      .then((d) => alive && setData(d))
      .catch(showError);
    return () => {
      alive = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [version, ...deps]);
  useEffect(() => {
    if (!live) return;
    let un: (() => void) | undefined;
    let gone = false;
    void modsApi()
      .onChanged(() => setVersion((v) => v + 1))
      .then((u) => (gone ? u() : (un = u)));
    return () => {
      gone = true;
      un?.();
    };
  }, [live]);
  return { data, setData, reload: () => setVersion((v) => v + 1) };
}

/** `#/mods?fix=mods.review&tab=…` (hash router search). */
export function hashParam(name: string): string | null {
  return new URLSearchParams(location.hash.split("?")[1] ?? "").get(name);
}

export const fmtSize = (bytes: number) =>
  bytes >= 1 << 30 ? `${(bytes / (1 << 30)).toFixed(1)} GB` : bytes >= 1 << 20 ? `${(bytes / (1 << 20)).toFixed(1)} MB` : `${Math.max(1, Math.round(bytes / 1024))} KB`;

/** Numbers of a value (`" 1.0 0.5"` → [1, 0.5]). */
export const nums = (v: string) => v.trim().split(/\s+/).map(Number).filter((n) => Number.isFinite(n));

/** Fixed decimals like the source token (`"1.0000"` → 4). */
export const decimalsOf = (v: string) => {
  const t = v.trim().split(/\s+/)[0] ?? "";
  const i = t.indexOf(".");
  return i < 0 ? 0 : Math.min(6, t.length - i - 1);
};

/** Multiplies every number of `base` by `f`, keeping decimals. */
export const scaleValue = (base: string, f: number) =>
  base
    .trim()
    .split(/\s+/)
    .map((t) => {
      const n = Number(t);
      return Number.isFinite(n) ? (n * f).toFixed(decimalsOf(t)) : t;
    })
    .join(" ");
