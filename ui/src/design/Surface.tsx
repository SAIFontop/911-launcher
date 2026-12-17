import { forwardRef, type HTMLAttributes } from "react";
import { cn } from "./cn";

/** Glass panel (DESIGN.md §5). `strong` = menus/popovers. */
export const Panel = forwardRef<HTMLDivElement, HTMLAttributes<HTMLDivElement> & { strong?: boolean; radius?: "md" | "lg" | "xl" }>(
  function Panel({ strong, radius = "lg", className, ...rest }, ref) {
    return (
      <div
        ref={ref}
        className={cn(
          strong ? "glass-strong" : "glass",
          radius === "md" ? "rounded-md" : radius === "xl" ? "rounded-xl" : "rounded-lg",
          className,
        )}
        {...rest}
      />
    );
  },
);

/** Shimmering loading block — no spinners (DESIGN.md §6). */
export function Skeleton({ className, rounded = "md" }: { className?: string; rounded?: "sm" | "md" | "lg" | "full" }) {
  return (
    <div
      aria-hidden
      className={cn(
        "animate-shimmer bg-[length:200%_100%]",
        "bg-[linear-gradient(90deg,var(--color-hover)_0%,var(--color-line-strong)_50%,var(--color-hover)_100%)]",
        rounded === "sm" ? "rounded-sm" : rounded === "lg" ? "rounded-lg" : rounded === "full" ? "rounded-full" : "rounded-md",
        className,
      )}
    />
  );
}
