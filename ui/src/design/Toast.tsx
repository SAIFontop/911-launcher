import { Toast as R } from "radix-ui";
import { CircleAlert, CircleCheck, Info, TriangleAlert, X } from "lucide-react";
import type { ReactNode } from "react";
import { create } from "zustand";
import { cn } from "./cn";

export type ToastTone = "info" | "ok" | "warn" | "danger";

export interface ToastItem {
  id: number;
  title: ReactNode;
  description?: ReactNode;
  tone: ToastTone;
}

interface ToastStore {
  items: ToastItem[];
  push(t: Omit<ToastItem, "id" | "tone"> & { tone?: ToastTone }): void;
  remove(id: number): void;
}

let seq = 0;
export const useToasts = create<ToastStore>()((set) => ({
  items: [],
  push: (t) => set((s) => ({ items: [...s.items.slice(-3), { tone: "info", ...t, id: ++seq }] })),
  remove: (id) => set((s) => ({ items: s.items.filter((i) => i.id !== id) })),
}));

/** Fire a toast from anywhere. */
export const toast = (t: Omit<ToastItem, "id" | "tone"> & { tone?: ToastTone }) => useToasts.getState().push(t);

const ICON: Record<ToastTone, ReactNode> = {
  info: <Info className="text-siren-blue" />,
  ok: <CircleCheck className="text-ok" />,
  warn: <TriangleAlert className="text-warn" />,
  danger: <CircleAlert className="text-danger" />,
};

const BAR: Record<ToastTone, string> = {
  info: "bg-siren-blue",
  ok: "bg-ok",
  warn: "bg-warn",
  danger: "bg-danger",
};

/** Bottom-corner toasts, gone after 4 seconds (DESIGN.md §10). */
export function Toaster({ closeLabel }: { closeLabel: string }) {
  const items = useToasts((s) => s.items);
  const remove = useToasts((s) => s.remove);
  return (
    <R.Provider duration={4000} swipeDirection="right">
      {items.map((t) => (
        <R.Root
          key={t.id}
          onOpenChange={(open) => !open && remove(t.id)}
          className={cn(
            "glass-strong relative flex w-[340px] items-start gap-3 overflow-hidden rounded-md py-3 ps-4 pe-2",
            "data-[state=open]:animate-toast-in data-[state=closed]:animate-toast-out",
            "data-[swipe=move]:translate-x-(--radix-toast-swipe-move-x) data-[swipe=end]:animate-fade-out",
          )}
        >
          <span aria-hidden className={cn("absolute inset-y-0 start-0 w-0.5", BAR[t.tone])} />
          <span className="mt-0.5 inline-flex [&_svg]:size-[18px] [&_svg]:stroke-[1.75]">{ICON[t.tone]}</span>
          <div className="flex min-w-0 flex-1 flex-col gap-0.5">
            <R.Title className="text-body font-semibold text-text">{t.title}</R.Title>
            {t.description && <R.Description className="text-small text-text-2">{t.description}</R.Description>}
          </div>
          <R.Close
            aria-label={closeLabel}
            className="inline-flex size-7 cursor-pointer items-center justify-center rounded-sm text-text-3 hover:bg-hover hover:text-text"
          >
            <X size={16} strokeWidth={1.75} />
          </R.Close>
        </R.Root>
      ))}
      <R.Viewport className="fixed end-5 bottom-5 z-[60] flex flex-col gap-2 outline-none" />
    </R.Provider>
  );
}
