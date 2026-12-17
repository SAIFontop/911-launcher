import { hasBackend } from "@/lib/ipc/backend";
import { commands } from "@/lib/ipc/core.gen";

/** The 911 Family community server. The desktop app opens it through the fixed link list. */
export const DISCORD_INVITE = "discord.gg/c91";

export function openDiscord(onError?: (e: unknown) => void): void {
  if (hasBackend()) commands.appOpenLink("discord").catch((e) => onError?.(e));
  else window.open(`https://${DISCORD_INVITE}`, "_blank", "noopener");
}
