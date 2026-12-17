import { useNavigate } from "@tanstack/react-router";
import { Bell, CircleAlert, Download, Info, RefreshCw, Users } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Button, cn, IconButton, Popover, PopoverContent, PopoverTrigger, Skeleton, toast } from "@/design";
import { playSound } from "@/lib/sound";
import { onNotification, useMarkNotificationsRead, useNotifications } from "@/lib/data";
import type { AppNotification, NotificationKind } from "@/lib/models";
import { usePrefs } from "./store";

const KIND_ICON: Record<NotificationKind, ReactNode> = {
  server_change: <RefreshCw className="text-siren-blue" />,
  fivem_update: <Download className="text-text-2" />,
  crash: <CircleAlert className="text-danger" />,
  slot_free: <Users className="text-ok" />,
  system: <Info className="text-text-2" />,
};

/** System notices tinted by their core `Notify` level. */
const LEVEL_TONE: Record<NonNullable<AppNotification["level"]>, string> = {
  info: "",
  success: "[&_svg]:text-ok",
  warning: "[&_svg]:text-warn",
  error: "[&_svg]:text-danger",
};

/** Live notifications that deserve a toast as well as the bell (DESIGN.md: few, important). */
function useLiveToasts() {
  const { t } = useTranslation();
  useEffect(
    () =>
      onNotification((n) => {
        if (!n.read) playSound("notify");
        if (n.kind === "crash") toast({ tone: "danger", title: t(`notify.${n.key}`, n.params) });
        else if (n.kind === "slot_free") toast({ tone: n.key === "queue.joined" ? "ok" : "warn", title: t(`notify.${n.key}`, n.params) });
        else if (n.kind === "system" && (n.level === "warning" || n.level === "error"))
          toast({ tone: "warn", title: t(`notify.${n.key}`, n.params) });
      }),
    [t],
  );
}

function useRelativeTime() {
  const { i18n } = useTranslation();
  const rtf = new Intl.RelativeTimeFormat(i18n.language, { numeric: "auto", style: "short" });
  return (iso: string) => {
    const diff = (new Date(iso).getTime() - Date.now()) / 1000;
    const abs = Math.abs(diff);
    if (abs < 3600) return rtf.format(Math.round(diff / 60), "minute");
    if (abs < 86400) return rtf.format(Math.round(diff / 3600), "hour");
    return rtf.format(Math.round(diff / 86400), "day");
  };
}

/** Title-bar bell with an unread dot and a glass popover. */
export function Notifications() {
  const { t } = useTranslation();
  const q = useNotifications();
  const markRead = useMarkNotificationsRead();
  const rel = useRelativeTime();
  const unread = q.data?.filter((n) => !n.read).length ?? 0;
  const navigate = useNavigate();
  const selectServer = usePrefs((s) => s.selectServer);
  const [open, setOpen] = useState(false);
  useLiveToasts();

  const openTarget = (n: AppNotification) => {
    if (n.kind === "crash") {
      setOpen(false);
      void navigate({ to: "/crashes" });
    } else if (n.server_key) {
      setOpen(false);
      selectServer(n.server_key);
      void navigate({ to: "/" });
    }
  };

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <IconButton label={t("titlebar.notifications")}>
          <Bell strokeWidth={1.75} />
          {unread > 0 && (
            <span className="absolute top-2 end-2 size-2 rounded-full border-2 border-bg-raised bg-accent shadow-[0_0_8px_var(--color-accent)]" />
          )}
        </IconButton>
      </PopoverTrigger>
      <PopoverContent>
        <div className="flex items-center justify-between px-4 pt-4 pb-3">
          <span className="flex items-center gap-2 text-body font-semibold text-text">
            {t("notifications.title")}
            {unread > 0 && <span className="font-mono text-small text-accent">{unread}</span>}
          </span>
          <Button variant="ghost" size="sm" disabled={unread === 0} onClick={() => markRead.mutate()}>
            {t("notifications.markAllRead")}
          </Button>
        </div>
        <ul className="flex max-h-[360px] flex-col overflow-y-auto px-2 pb-2">
          {q.isLoading &&
            Array.from({ length: 3 }, (_, i) => (
              <li key={i} className="flex gap-3 p-3">
                <Skeleton className="size-8" />
                <div className="flex flex-1 flex-col gap-2">
                  <Skeleton className="h-3 w-4/5" rounded="sm" />
                  <Skeleton className="h-3 w-1/3" rounded="sm" />
                </div>
              </li>
            ))}
          {q.data?.length === 0 && <li className="px-3 py-8 text-center text-body text-text-3">{t("notifications.empty")}</li>}
          {q.data?.map((n) => {
            const clickable = n.kind === "crash" || !!n.server_key;
            return (
              <li key={n.id}>
                <button
                  type="button"
                  disabled={!clickable}
                  onClick={() => openTarget(n)}
                  className={cn(
                    "relative flex w-full items-start gap-3 rounded-md p-3 text-start transition-colors duration-(--dur-fast)",
                    clickable ? "cursor-pointer hover:bg-hover" : "cursor-default",
                  )}
                >
                  <span
                    className={cn(
                      "inline-flex size-8 shrink-0 items-center justify-center rounded-md border border-line bg-hover [&_svg]:size-4 [&_svg]:stroke-[1.75]",
                      n.kind === "system" && n.level && LEVEL_TONE[n.level],
                    )}
                  >
                    {KIND_ICON[n.kind] ?? KIND_ICON.system}
                  </span>
                  <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                    <span className={cn("text-body", n.read ? "text-text-2" : "text-text")}>{t(`notify.${n.key}`, n.params)}</span>
                    <span className="text-small text-text-3">{rel(n.at)}</span>
                  </span>
                  {!n.read && <span className="mt-2 size-1.5 shrink-0 rounded-full bg-accent" />}
                </button>
              </li>
            );
          })}
        </ul>
      </PopoverContent>
    </Popover>
  );
}
