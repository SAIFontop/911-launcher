import { Select as RSelect, Switch, Tabs as RTabs } from "radix-ui";
import { Check, ChevronDown } from "lucide-react";
import { forwardRef, type InputHTMLAttributes, type ReactNode } from "react";
import { cn } from "./cn";

/* ---------------- Toggle (Radix Switch) ---------------- */

interface ToggleProps {
  checked: boolean;
  onCheckedChange(v: boolean): void;
  label?: string;
  disabled?: boolean;
  id?: string;
}

export function Toggle({ checked, onCheckedChange, label, disabled, id }: ToggleProps) {
  return (
    <Switch.Root
      id={id}
      checked={checked}
      onCheckedChange={onCheckedChange}
      disabled={disabled}
      aria-label={label}
      className={cn(
        "relative inline-flex h-6 w-11 shrink-0 cursor-pointer items-center rounded-full border border-line-strong bg-hover p-0.5",
        "transition-[background-color,border-color,box-shadow] duration-(--dur-base) ease-launch",
        "data-[state=checked]:border-accent data-[state=checked]:bg-accent data-[state=checked]:shadow-[0_0_16px_var(--color-accent-glow)]",
        "disabled:cursor-not-allowed disabled:opacity-40",
      )}
    >
      <Switch.Thumb
        className={cn(
          "block size-4.5 rounded-full bg-text transition-transform duration-(--dur-base) ease-launch",
          "data-[state=checked]:translate-x-5 rtl:data-[state=checked]:-translate-x-5",
        )}
      />
    </Switch.Root>
  );
}

/* ---------------- Tabs ---------------- */

export interface TabItem {
  value: string;
  label: ReactNode;
  icon?: ReactNode;
}

interface TabsProps {
  value: string;
  onValueChange(v: string): void;
  items: TabItem[];
  children?: ReactNode;
  className?: string;
}

export function Tabs({ value, onValueChange, items, children, className }: TabsProps) {
  return (
    <RTabs.Root value={value} onValueChange={onValueChange} className={className}>
      <RTabs.List className="relative flex gap-1 border-b border-line">
        {items.map((it) => (
          <RTabs.Trigger
            key={it.value}
            value={it.value}
            className={cn(
              "relative -mb-px flex h-10 cursor-pointer items-center gap-2 px-3 text-body font-medium text-text-2",
              "transition-colors duration-(--dur-fast) ease-launch hover:text-text [&_svg]:size-4",
              "after:absolute after:inset-x-2 after:bottom-0 after:h-0.5 after:rounded-full after:bg-accent after:opacity-0",
              "after:shadow-[0_0_12px_var(--color-accent-glow)] after:transition-opacity after:duration-(--dur-base)",
              "data-[state=active]:text-text data-[state=active]:after:opacity-100",
            )}
          >
            {it.icon}
            {it.label}
          </RTabs.Trigger>
        ))}
      </RTabs.List>
      {children}
    </RTabs.Root>
  );
}
export const TabPanel = RTabs.Content;

/* ---------------- Select ---------------- */

export interface SelectOption {
  value: string;
  label: ReactNode;
  icon?: ReactNode;
}

interface SelectProps {
  value: string;
  onValueChange(v: string): void;
  options: SelectOption[];
  label?: string;
  className?: string;
}

export function Select({ value, onValueChange, options, label, className }: SelectProps) {
  return (
    <RSelect.Root value={value} onValueChange={onValueChange}>
      <RSelect.Trigger
        aria-label={label}
        className={cn(
          "glass inline-flex h-10 min-w-44 cursor-pointer items-center justify-between gap-2 rounded-md px-3 text-body text-text",
          "transition-[border-color] duration-(--dur-fast) ease-launch hover:border-line-strong data-[state=open]:border-line-strong",
          className,
        )}
      >
        <RSelect.Value />
        <RSelect.Icon className="text-text-3">
          <ChevronDown size={16} strokeWidth={1.75} />
        </RSelect.Icon>
      </RSelect.Trigger>
      <RSelect.Portal>
        <RSelect.Content
          position="popper"
          sideOffset={6}
          className="glass-strong z-50 min-w-(--radix-select-trigger-width) overflow-hidden rounded-md p-1 data-[state=open]:animate-pop-in"
        >
          <RSelect.Viewport>
            {options.map((o) => (
              <RSelect.Item
                key={o.value}
                value={o.value}
                className={cn(
                  "relative flex h-9 cursor-pointer items-center gap-2 rounded-sm ps-8 pe-3 text-body text-text-2 outline-none select-none",
                  "data-[highlighted]:bg-hover data-[highlighted]:text-text data-[state=checked]:text-text [&_svg]:size-4",
                )}
              >
                <RSelect.ItemIndicator className="absolute start-2 inline-flex text-accent">
                  <Check size={16} strokeWidth={2} />
                </RSelect.ItemIndicator>
                {o.icon}
                <RSelect.ItemText>{o.label}</RSelect.ItemText>
              </RSelect.Item>
            ))}
          </RSelect.Viewport>
        </RSelect.Content>
      </RSelect.Portal>
    </RSelect.Root>
  );
}

/* ---------------- Input ---------------- */

interface InputProps extends InputHTMLAttributes<HTMLInputElement> {
  icon?: ReactNode;
  trailing?: ReactNode;
  invalid?: boolean;
}

export const Input = forwardRef<HTMLInputElement, InputProps>(function Input(
  { icon, trailing, invalid, className, ...rest },
  ref,
) {
  return (
    <label
      className={cn(
        "glass flex h-10 items-center gap-2 rounded-md px-3 text-text-3",
        "transition-[border-color,box-shadow] duration-(--dur-fast) ease-launch hover:border-line-strong",
        "focus-within:border-siren-blue/60 focus-within:shadow-[0_0_0_3px_var(--color-siren-blue-glow)]",
        invalid && "border-danger/60! focus-within:shadow-[0_0_0_3px_rgba(255,77,77,0.2)]",
        className,
      )}
    >
      {icon && <span className="inline-flex [&_svg]:size-4">{icon}</span>}
      <input
        ref={ref}
        className="h-full min-w-0 flex-1 bg-transparent text-body text-text outline-none placeholder:text-text-3"
        {...rest}
      />
      {trailing}
    </label>
  );
});
