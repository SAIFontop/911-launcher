import { AudioLines, Car, FileCode2, Gamepad2, Palette, Plug } from "lucide-react";
import { cn, Tooltip } from "@/design";
import { useModsT } from "./i18n";
import type { Category, PureCompat } from "./ipc.gen";

export const CATEGORY_ICON: Record<Category, typeof Car> = {
  audio: AudioLines,
  graphics: Palette,
  models: Car,
  gameplay_data: Gamepad2,
  scripts: FileCode2,
  plugin: Plug,
};

/** Per-category tint for the card art (no images in the package). */
export const CATEGORY_TINT: Record<Category, string> = {
  audio: "47,123,255",
  graphics: "255,176,32",
  models: "255,45,85",
  gameplay_data: "46,229,157",
  scripts: "155,161,174",
  plugin: "255,77,77",
};

/** Three dots for pureLevel 0 / 1 / 2. */
export function PureDots({ compat }: { compat: PureCompat }) {
  const { tm } = useModsT();
  const levels = [compat.level0, compat.level1, compat.level2];
  return (
    <Tooltip
      content={
        <span className="flex flex-col gap-1">
          <span className="font-medium">{tm("pure.title")}</span>
          {levels.map((ok, i) => (
            <span key={i} className="flex items-center gap-2">
              <span className={cn("size-1.5 rounded-full", ok ? "bg-ok" : "bg-danger")} />
              {tm("pure.level", { level: i })}: {ok ? tm("pure.ok") : tm("pure.blocked")}
            </span>
          ))}
          <span className="max-w-60 text-text-3">{tm("pure.line")}</span>
        </span>
      }
    >
      <span className="flex items-center gap-1 rounded-sm px-1.5 py-1" aria-label={tm("pure.title")}>
        {levels.map((ok, i) => (
          <span key={i} className={cn("flex size-4 items-center justify-center rounded-sm font-mono text-[10px] tnum", ok ? "bg-ok/15 text-ok" : "bg-hover text-text-3 line-through")}>
            {i}
          </span>
        ))}
      </span>
    </Tooltip>
  );
}

