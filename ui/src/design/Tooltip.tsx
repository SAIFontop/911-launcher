import { Tooltip as R } from "radix-ui";
import type { ReactNode } from "react";
import { cn } from "./cn";

export const TooltipProvider = ({ children }: { children: ReactNode }) => (
  <R.Provider delayDuration={250} skipDelayDuration={150}>
    {children}
  </R.Provider>
);

interface TooltipProps {
  content: ReactNode;
  children: ReactNode;
  side?: "top" | "right" | "bottom" | "left";
  shortcut?: string;
}

export function Tooltip({ content, children, side = "top", shortcut }: TooltipProps) {
  return (
    <R.Root>
      <R.Trigger asChild>{children}</R.Trigger>
      <R.Portal>
        <R.Content
          side={side}
          sideOffset={8}
          className={cn(
            "glass-strong z-50 flex items-center gap-2 rounded-sm px-2.5 py-1.5 text-small font-medium text-text",
            "data-[state=delayed-open]:animate-pop-in data-[state=instant-open]:animate-fade-in data-[state=closed]:animate-fade-out",
          )}
        >
          {content}
          {shortcut && <span className="font-mono text-micro text-text-3">{shortcut}</span>}
        </R.Content>
      </R.Portal>
    </R.Root>
  );
}
