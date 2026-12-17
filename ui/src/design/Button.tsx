import { Slot } from "radix-ui";
import { forwardRef, type ButtonHTMLAttributes, type ReactNode } from "react";
import { cn } from "./cn";
import { Tooltip } from "./Tooltip";

export type ButtonVariant = "primary" | "secondary" | "ghost" | "danger";
export type ButtonSize = "sm" | "md" | "lg";

const VARIANT: Record<ButtonVariant, string> = {
  // Red — reserved for the single main action of a screen (DESIGN.md §2, §10).
  primary:
    "bg-accent text-accent-ink shadow-[inset_0_1px_0_rgba(255,255,255,0.18)] hover:shadow-glow-accent active:brightness-95",
  secondary: "glass text-text hover:border-line-strong hover:bg-hover",
  ghost: "text-text-2 hover:text-text hover:bg-hover",
  danger: "border border-danger/40 bg-danger/10 text-danger hover:bg-danger/20 hover:border-danger/60",
};

const SIZE: Record<ButtonSize, string> = {
  sm: "h-8 px-3 text-small gap-1.5",
  md: "h-10 px-4 text-body gap-2",
  lg: "h-12 px-6 text-body gap-2.5",
};

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  size?: ButtonSize;
  icon?: ReactNode;
  asChild?: boolean;
}

export const Button = forwardRef<HTMLButtonElement, ButtonProps>(function Button(
  { variant = "secondary", size = "md", icon, asChild, className, children, ...rest },
  ref,
) {
  const Comp = asChild ? Slot.Root : "button";
  return (
    <Comp
      ref={ref}
      className={cn(
        "inline-flex shrink-0 cursor-pointer items-center justify-center rounded-md font-semibold whitespace-nowrap",
        "transition-[background-color,border-color,box-shadow,color,transform] duration-(--dur-fast) ease-launch active:scale-[0.98]",
        "disabled:pointer-events-none disabled:opacity-40",
        "[&_svg]:size-[18px] [&_svg]:shrink-0",
        VARIANT[variant],
        SIZE[size],
        className,
      )}
      {...rest}
    >
      {asChild ? (
        children
      ) : (
        <>
          {icon}
          {children}
        </>
      )}
    </Comp>
  );
});

export interface IconButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  label: string;
  tooltipSide?: "top" | "right" | "bottom" | "left";
  shortcut?: string;
  active?: boolean;
  tone?: "default" | "danger";
  noTooltip?: boolean;
}

/** 36 × 36, glass on hover (DESIGN.md §10). */
export const IconButton = forwardRef<HTMLButtonElement, IconButtonProps>(function IconButton(
  { label, tooltipSide = "bottom", shortcut, active, tone = "default", noTooltip, className, children, ...rest },
  ref,
) {
  const btn = (
    <button
      ref={ref}
      type="button"
      aria-label={label}
      className={cn(
        "relative inline-flex size-9 shrink-0 cursor-pointer items-center justify-center rounded-md border border-transparent text-text-2",
        "transition-[background-color,border-color,color] duration-(--dur-fast) ease-launch",
        "hover:border-line hover:bg-glass hover:text-text hover:backdrop-blur-xl active:bg-press",
        "disabled:pointer-events-none disabled:opacity-40 [&_svg]:size-[18px]",
        active && "border-line bg-glass text-text",
        tone === "danger" && "hover:border-danger/40 hover:bg-danger/15 hover:text-danger",
        className,
      )}
      {...rest}
    >
      {children}
    </button>
  );
  if (noTooltip) return btn;
  return (
    <Tooltip content={label} side={tooltipSide} shortcut={shortcut}>
      {btn}
    </Tooltip>
  );
});
