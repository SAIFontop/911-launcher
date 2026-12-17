import { Direction } from "radix-ui";
import { forwardRef, type ButtonHTMLAttributes, type ReactNode } from "react";
import { cn } from "./cn";
import { Tooltip } from "./Tooltip";

interface RailItemProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  icon: ReactNode;
  label: string;
  active?: boolean;
  badge?: boolean;
}

/** Icon-only rail entry; name as tooltip; active = 3px red edge + glow, white icon (DESIGN.md §7). */
export const RailItem = forwardRef<HTMLButtonElement, RailItemProps>(function RailItem(
  { icon, label, active, badge, className, ...rest },
  ref,
) {
  const dir = Direction.useDirection();
  return (
    <Tooltip content={label} side={dir === "rtl" ? "left" : "right"}>
      <button
        ref={ref}
        type="button"
        aria-label={label}
        aria-current={active ? "page" : undefined}
        className={cn(
          "group relative flex h-12 w-full cursor-pointer items-center justify-center",
          "text-text-3 transition-colors duration-(--dur-fast) ease-launch hover:text-text-2",
          active && "text-text",
          className,
        )}
        {...rest}
      >
        <span
          aria-hidden
          className={cn(
            "absolute inset-y-2.5 start-0 w-[3px] rounded-e-full bg-accent shadow-[0_0_14px_var(--color-accent),0_0_4px_var(--color-accent)]",
            "transition-[opacity,transform] duration-(--dur-base) ease-launch",
            active ? "scale-y-100 opacity-100" : "scale-y-50 opacity-0",
          )}
        />
        <span
          className={cn(
            "relative inline-flex size-10 items-center justify-center rounded-md transition-colors duration-(--dur-fast) ease-launch",
            "group-hover:bg-hover [&_svg]:size-5 [&_svg]:stroke-[1.75]",
            active && "bg-[radial-gradient(closest-side,var(--color-accent-glow),transparent)] group-hover:bg-[radial-gradient(closest-side,var(--color-accent-glow),transparent)]",
          )}
        >
          {icon}
          {badge && <span className="absolute top-1.5 end-1.5 size-1.5 rounded-full bg-accent" />}
        </span>
      </button>
    </Tooltip>
  );
});
