import { Dialog as RDialog, DropdownMenu, Popover as RPopover } from "radix-ui";
import { Check, X } from "lucide-react";
import type { ReactNode } from "react";
import { cn } from "./cn";
import { IconButton } from "./Button";

const overlayCls =
  "fixed inset-0 z-40 bg-bg/60 backdrop-blur-sm data-[state=open]:animate-fade-in data-[state=closed]:animate-fade-out";

/* ---------------- Drawer ---------------- */

interface DrawerProps {
  open: boolean;
  onOpenChange(open: boolean): void;
  title: ReactNode;
  description?: ReactNode;
  closeLabel: string;
  children: ReactNode;
  footer?: ReactNode;
  /** Optional media above the title (e.g. server art). */
  header?: ReactNode;
  width?: number;
}

/** Side drawer from the inline-end edge. Strong glass + dim, blurred backdrop. */
export function Drawer({ open, onOpenChange, title, description, closeLabel, children, footer, header, width = 420 }: DrawerProps) {
  return (
    <RDialog.Root open={open} onOpenChange={onOpenChange}>
      <RDialog.Portal>
        <RDialog.Overlay className={overlayCls} />
        <RDialog.Content
          style={{ width }}
          className={cn(
            "glass-strong fixed inset-y-2 end-2 z-50 flex flex-col overflow-hidden rounded-lg outline-none",
            "data-[state=open]:animate-drawer-in data-[state=closed]:animate-drawer-out",
            "rtl:data-[state=open]:animate-drawer-in-rtl rtl:data-[state=closed]:animate-drawer-out-rtl",
          )}
        >
          {header}
          <div className="flex items-start gap-3 px-6 pt-5 pb-4">
            <div className="flex min-w-0 flex-1 flex-col gap-1">
              <RDialog.Title className="font-display text-h2 font-semibold tracking-[0.02em] text-text uppercase">{title}</RDialog.Title>
              {description ? (
                <RDialog.Description className="text-body text-text-2">{description}</RDialog.Description>
              ) : (
                <RDialog.Description className="sr-only">{title}</RDialog.Description>
              )}
            </div>
            <RDialog.Close asChild>
              <IconButton label={closeLabel} noTooltip>
                <X strokeWidth={1.75} />
              </IconButton>
            </RDialog.Close>
          </div>
          <div className="min-h-0 flex-1 overflow-y-auto px-6 pb-6">{children}</div>
          {footer && <div className="flex items-center gap-3 border-t border-line px-6 py-4">{footer}</div>}
        </RDialog.Content>
      </RDialog.Portal>
    </RDialog.Root>
  );
}

/* ---------------- Dialog ---------------- */

interface DialogProps {
  open: boolean;
  onOpenChange(open: boolean): void;
  title: ReactNode;
  description?: ReactNode;
  children?: ReactNode;
  footer?: ReactNode;
  width?: number;
  closeLabel: string;
}

export function Dialog({ open, onOpenChange, title, description, children, footer, width = 440, closeLabel }: DialogProps) {
  return (
    <RDialog.Root open={open} onOpenChange={onOpenChange}>
      <RDialog.Portal>
        <RDialog.Overlay className={overlayCls} />
        <RDialog.Content
          style={{ width }}
          className={cn(
            "glass-strong fixed top-1/2 left-1/2 z-50 -translate-x-1/2 -translate-y-1/2 rounded-lg outline-none",
            "data-[state=open]:animate-pop-in data-[state=closed]:animate-pop-out",
          )}
        >
          <div className="flex items-start gap-3 px-6 pt-5">
            <div className="flex flex-1 flex-col gap-1">
              <RDialog.Title className="text-h2 font-semibold text-text">{title}</RDialog.Title>
              <RDialog.Description className={cn("text-body text-text-2", !description && "sr-only")}>
                {description ?? title}
              </RDialog.Description>
            </div>
            <RDialog.Close asChild>
              <IconButton label={closeLabel} noTooltip>
                <X strokeWidth={1.75} />
              </IconButton>
            </RDialog.Close>
          </div>
          {children && <div className="px-6 pt-4">{children}</div>}
          {footer && <div className="flex justify-end gap-3 px-6 pt-5 pb-5">{footer}</div>}
          {!footer && <div className="h-5" />}
        </RDialog.Content>
      </RDialog.Portal>
    </RDialog.Root>
  );
}

/* ---------------- Menu (dropdown) ---------------- */

export const Menu = DropdownMenu.Root;
export const MenuTrigger = DropdownMenu.Trigger;

export function MenuContent({
  children,
  align = "start",
  side = "bottom",
  className,
}: {
  children: ReactNode;
  align?: "start" | "center" | "end";
  side?: "top" | "bottom" | "left" | "right";
  className?: string;
}) {
  return (
    <DropdownMenu.Portal>
      <DropdownMenu.Content
        align={align}
        side={side}
        sideOffset={8}
        className={cn(
          "glass-strong z-50 min-w-56 rounded-md p-1 data-[state=open]:animate-pop-in data-[state=closed]:animate-fade-out",
          className,
        )}
      >
        {children}
      </DropdownMenu.Content>
    </DropdownMenu.Portal>
  );
}

const itemCls = cn(
  "relative flex h-9 cursor-pointer items-center gap-2.5 rounded-sm px-2.5 text-body text-text-2 outline-none select-none",
  "data-[highlighted]:bg-hover data-[highlighted]:text-text data-[disabled]:pointer-events-none data-[disabled]:opacity-40",
  "[&_svg]:size-4 [&_svg]:shrink-0",
);

export function MenuItem({
  children,
  icon,
  onSelect,
  hint,
  tone,
  disabled,
}: {
  children: ReactNode;
  icon?: ReactNode;
  onSelect?: () => void;
  hint?: ReactNode;
  tone?: "danger";
  disabled?: boolean;
}) {
  return (
    <DropdownMenu.Item
      onSelect={onSelect}
      disabled={disabled}
      className={cn(itemCls, tone === "danger" && "text-danger data-[highlighted]:text-danger")}
    >
      {icon}
      <span className="flex-1">{children}</span>
      {hint && <span className="text-small text-text-3">{hint}</span>}
    </DropdownMenu.Item>
  );
}

export function MenuRadioGroup({ value, onValueChange, children }: { value: string; onValueChange(v: string): void; children: ReactNode }) {
  return (
    <DropdownMenu.RadioGroup value={value} onValueChange={onValueChange}>
      {children}
    </DropdownMenu.RadioGroup>
  );
}

export function MenuRadioItem({ value, children, icon, hint }: { value: string; children: ReactNode; icon?: ReactNode; hint?: ReactNode }) {
  return (
    <DropdownMenu.RadioItem value={value} className={cn(itemCls, "data-[state=checked]:text-text")}>
      {icon}
      <span className="flex-1">{children}</span>
      {hint && <span className="text-small text-text-3">{hint}</span>}
      <DropdownMenu.ItemIndicator className="inline-flex text-accent">
        <Check strokeWidth={2} />
      </DropdownMenu.ItemIndicator>
    </DropdownMenu.RadioItem>
  );
}

export function MenuLabel({ children }: { children: ReactNode }) {
  return (
    <DropdownMenu.Label className="px-2.5 pt-2 pb-1 text-micro font-semibold tracking-[0.06em] text-text-3 uppercase">
      {children}
    </DropdownMenu.Label>
  );
}

export const MenuSeparator = () => <DropdownMenu.Separator className="mx-1 my-1 h-px bg-line" />;

/* ---------------- Popover ---------------- */

export const Popover = RPopover.Root;
export const PopoverTrigger = RPopover.Trigger;

export function PopoverContent({
  children,
  align = "end",
  className,
  width = 360,
}: {
  children: ReactNode;
  align?: "start" | "center" | "end";
  className?: string;
  width?: number;
}) {
  return (
    <RPopover.Portal>
      <RPopover.Content
        align={align}
        sideOffset={8}
        style={{ width }}
        className={cn(
          "glass-strong z-50 overflow-hidden rounded-lg outline-none data-[state=open]:animate-pop-in data-[state=closed]:animate-fade-out",
          className,
        )}
      >
        {children}
      </RPopover.Content>
    </RPopover.Portal>
  );
}
