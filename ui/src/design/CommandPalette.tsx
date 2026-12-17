import { Dialog as RDialog } from "radix-ui";
import { CornerDownLeft, Search } from "lucide-react";
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { cn } from "./cn";
import { Kbd } from "./Tag";

export interface CommandItem {
  id: string;
  label: string;
  icon?: ReactNode;
  /** Extra words to match on. */
  keywords?: string[];
  hint?: ReactNode;
  shortcut?: string;
  onSelect(): void;
}

export interface CommandGroup {
  id: string;
  label: string;
  items: CommandItem[];
  /** Items already searched by the caller (e.g. a backend search): shown as given, not fuzzy-filtered. */
  presearched?: boolean;
}

interface CommandPaletteProps {
  open: boolean;
  onOpenChange(open: boolean): void;
  groups: CommandGroup[];
  placeholder: string;
  emptyLabel: string;
  hints: { navigate: string; select: string; close: string };
  /** Called with the typed text (to run a backend search and feed `presearched` groups). */
  onQueryChange?: (query: string) => void;
}

/** Subsequence fuzzy score: higher is better, -1 = no match. */
export function fuzzyScore(query: string, text: string): number {
  const q = query.trim().toLowerCase();
  if (!q) return 0;
  const s = text.toLowerCase();
  const idx = s.indexOf(q);
  if (idx >= 0) return 1000 - idx * 2 - (s.length - q.length) * 0.1;
  let score = 0;
  let pos = 0;
  let streak = 0;
  for (const ch of q) {
    if (ch === " ") continue;
    const found = s.indexOf(ch, pos);
    if (found < 0) return -1;
    streak = found === pos ? streak + 1 : 0;
    score += 10 + streak * 5 - (found - pos);
    pos = found + 1;
  }
  return score;
}

export function filterGroups(groups: CommandGroup[], query: string): CommandGroup[] {
  if (!query.trim()) return groups;
  return groups
    .map((g) => (g.presearched ? g : {
      ...g,
      items: g.items
        .map((it) => ({
          it,
          score: Math.max(fuzzyScore(query, it.label), ...(it.keywords ?? []).map((k) => fuzzyScore(query, k) - 20)),
        }))
        .filter((x) => x.score >= 0)
        .sort((a, b) => b.score - a.score)
        .map((x) => x.it),
    }))
    .filter((g) => g.items.length > 0);
}

/** Ctrl+K palette: navigation, servers, commands (DESIGN.md §10). */
export function CommandPalette({ open, onOpenChange, groups, placeholder, emptyLabel, hints, onQueryChange }: CommandPaletteProps) {
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const listRef = useRef<HTMLDivElement>(null);
  const filtered = useMemo(() => filterGroups(groups, query), [groups, query]);
  const flat = useMemo(() => filtered.flatMap((g) => g.items), [filtered]);

  useEffect(() => {
    if (!open) setQuery("");
  }, [open]);
  useEffect(() => setActive(0), [query]);
  useEffect(() => onQueryChange?.(query), [query, onQueryChange]);
  useEffect(() => {
    listRef.current?.querySelector(`[data-index="${active}"]`)?.scrollIntoView({ block: "nearest" });
  }, [active]);

  const run = (item: CommandItem | undefined) => {
    if (!item) return;
    onOpenChange(false);
    item.onSelect();
  };

  let index = -1;
  return (
    <RDialog.Root open={open} onOpenChange={onOpenChange}>
      <RDialog.Portal>
        <RDialog.Overlay className="fixed inset-0 z-40 bg-bg/55 backdrop-blur-sm data-[state=open]:animate-fade-in data-[state=closed]:animate-fade-out" />
        <RDialog.Content
          aria-describedby={undefined}
          onKeyDown={(e) => {
            if (e.key === "ArrowDown") {
              e.preventDefault();
              setActive((a) => Math.min(flat.length - 1, a + 1));
            } else if (e.key === "ArrowUp") {
              e.preventDefault();
              setActive((a) => Math.max(0, a - 1));
            } else if (e.key === "Enter") {
              e.preventDefault();
              run(flat[active]);
            }
          }}
          className={cn(
            "glass-strong fixed top-[96px] left-1/2 z-50 flex w-[600px] -translate-x-1/2 flex-col overflow-hidden rounded-lg outline-none",
            "shadow-[0_0_0_1px_var(--color-line),0_24px_80px_-20px_var(--color-siren-blue-glow)]",
            "data-[state=open]:animate-pop-in data-[state=closed]:animate-pop-out",
          )}
        >
          <RDialog.Title className="sr-only">{placeholder}</RDialog.Title>
          <div className="flex h-14 items-center gap-3 border-b border-line px-4">
            <Search className="size-5 text-text-3" strokeWidth={1.75} />
            <input
              autoFocus
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder={placeholder}
              aria-label={placeholder}
              className="h-full flex-1 bg-transparent text-[15px] text-text outline-none placeholder:text-text-3"
            />
            <Kbd>Esc</Kbd>
          </div>
          <div ref={listRef} role="listbox" className="max-h-[380px] overflow-y-auto p-2">
            {filtered.length === 0 && <div className="px-3 py-10 text-center text-body text-text-3">{emptyLabel}</div>}
            {filtered.map((g) => (
              <div key={g.id} role="group" aria-label={g.label} className="pb-1">
                <div className="px-3 pt-2 pb-1.5 text-micro font-semibold tracking-[0.06em] text-text-3 uppercase">{g.label}</div>
                {g.items.map((it) => {
                  index += 1;
                  const i = index;
                  const isActive = i === active;
                  return (
                    <div
                      key={it.id}
                      role="option"
                      aria-selected={isActive}
                      data-index={i}
                      onMouseMove={() => setActive(i)}
                      onClick={() => run(it)}
                      className={cn(
                        "relative flex h-10 cursor-pointer items-center gap-3 rounded-md px-3 text-body text-text-2",
                        "[&_svg]:size-[18px] [&_svg]:shrink-0 [&_svg]:stroke-[1.75]",
                        isActive && "bg-hover text-text",
                      )}
                    >
                      {isActive && <span className="absolute inset-y-2 start-0 w-0.5 rounded-full bg-accent" />}
                      <span className={cn("inline-flex", isActive ? "text-text" : "text-text-3")}>{it.icon}</span>
                      <span className="flex-1 truncate">{it.label}</span>
                      {it.hint && <span className="text-small text-text-3">{it.hint}</span>}
                      {it.shortcut && <Kbd>{it.shortcut}</Kbd>}
                      {isActive && <CornerDownLeft className="text-text-3 rtl:-scale-x-100" />}
                    </div>
                  );
                })}
              </div>
            ))}
          </div>
          <div className="flex h-10 items-center gap-5 border-t border-line px-4 text-small text-text-3">
            <span className="flex items-center gap-1.5">
              <Kbd>↑</Kbd>
              <Kbd>↓</Kbd>
              {hints.navigate}
            </span>
            <span className="flex items-center gap-1.5">
              <Kbd>↵</Kbd>
              {hints.select}
            </span>
            <span className="flex items-center gap-1.5">
              <Kbd>Esc</Kbd>
              {hints.close}
            </span>
          </div>
        </RDialog.Content>
      </RDialog.Portal>
    </RDialog.Root>
  );
}
