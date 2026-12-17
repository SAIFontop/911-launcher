import { Copy, Minus, Search, Square, X } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { cn, DiscordIcon, IconButton, Kbd, Tooltip, Wordmark } from "@/design";
import { openDiscord } from "@/lib/community";
import { Notifications } from "./Notifications";
import { useUi } from "./store";
import { appWindow } from "./window";

function WindowButton({
  label,
  onClick,
  danger,
  children,
}: {
  label: string;
  onClick(): void;
  danger?: boolean;
  children: React.ReactNode;
}) {
  // Our own tooltip, never the native Windows one (DESIGN.md §2).
  return (
    <Tooltip content={label} side="bottom">
      <button
        type="button"
        aria-label={label}
        onClick={onClick}
        className={cn(
          "inline-flex h-full w-12 cursor-pointer items-center justify-center text-text-2",
          "transition-colors duration-(--dur-fast) ease-launch [&_svg]:size-4 [&_svg]:stroke-[1.5]",
          danger ? "hover:bg-danger hover:text-text" : "hover:bg-hover hover:text-text",
        )}
      >
        {children}
      </button>
    </Tooltip>
  );
}

/** 44px custom title bar: wordmark, search (opens palette), bell, window controls (DESIGN.md §7). */
export function TitleBar() {
  const { t } = useTranslation();
  const setPaletteOpen = useUi((s) => s.setPaletteOpen);
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    let off: (() => void) | undefined;
    const sync = () => void appWindow.isMaximized().then(setMaximized);
    sync();
    void appWindow.onResized(sync).then((u) => (off = u));
    return () => off?.();
  }, []);

  return (
    <header data-tauri-drag-region className="relative z-30 flex h-titlebar shrink-0 items-center border-b border-line bg-bg-raised">
      <div data-tauri-drag-region className="flex h-full items-center ps-5 pe-6">
        <Wordmark suffix={t("app.suffix")} />
      </div>

      <button
        type="button"
        onClick={() => setPaletteOpen(true)}
        className={cn(
          "group flex h-8 w-[420px] max-w-[40%] cursor-pointer items-center gap-2.5 rounded-md border border-line bg-hover px-3 text-start",
          "transition-[border-color,background-color] duration-(--dur-fast) ease-launch hover:border-line-strong hover:bg-press",
        )}
      >
        <Search className="size-4 text-text-3" strokeWidth={1.75} />
        <span className="flex-1 truncate text-small text-text-3 group-hover:text-text-2">{t("titlebar.search")}</span>
        <span className="flex items-center gap-1" dir="ltr">
          <Kbd>Ctrl</Kbd>
          <Kbd>K</Kbd>
        </span>
      </button>

      <div data-tauri-drag-region className="h-full flex-1" />

      <div className="flex h-full items-center gap-1 pe-2">
        <IconButton label={t("titlebar.discord")} onClick={() => openDiscord()} className="hover:text-[#5865F2]" data-testid="titlebar-discord">
          <DiscordIcon />
        </IconButton>
        <Notifications />
      </div>
      <div className="flex h-full items-stretch border-s border-line" dir="ltr">
        <WindowButton label={t("titlebar.minimize")} onClick={() => void appWindow.minimize()}>
          <Minus />
        </WindowButton>
        <WindowButton
          label={maximized ? t("titlebar.restore") : t("titlebar.maximize")}
          onClick={() => void appWindow.toggleMaximize()?.then(() => appWindow.isMaximized().then(setMaximized))}
        >
          {maximized ? <Copy className="-scale-x-100" /> : <Square className="size-3.5!" />}
        </WindowButton>
        <WindowButton label={t("titlebar.close")} danger onClick={() => void appWindow.close()}>
          <X />
        </WindowButton>
      </div>
    </header>
  );
}
