import type { ReactNode } from "react";
import { cn } from "./cn";

export interface Column<T> {
  key: string;
  header: ReactNode;
  cell(row: T): ReactNode;
  align?: "start" | "end";
  mono?: boolean;
  width?: string;
}

interface DataTableProps<T> {
  columns: Column<T>[];
  rows: T[];
  rowKey(row: T): string;
  onRowClick?: (row: T) => void;
  className?: string;
  maxHeight?: number;
}

/** For advanced pages only (resources, players, files) — never on Play (DESIGN.md §2). */
export function DataTable<T>({ columns, rows, rowKey, onRowClick, className, maxHeight = 360 }: DataTableProps<T>) {
  return (
    <div className={cn("glass overflow-hidden rounded-lg", className)}>
      <div className="overflow-auto" style={{ maxHeight }}>
        <table className="w-full border-collapse text-body">
          <thead className="sticky top-0 z-10 bg-glass-strong backdrop-blur-xl">
            <tr>
              {columns.map((c) => (
                <th
                  key={c.key}
                  style={{ width: c.width }}
                  className={cn(
                    "h-10 border-b border-line px-4 text-micro font-semibold tracking-[0.06em] text-text-3 uppercase",
                    c.align === "end" ? "text-end" : "text-start",
                  )}
                >
                  {c.header}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {rows.map((r) => (
              <tr
                key={rowKey(r)}
                onClick={onRowClick ? () => onRowClick(r) : undefined}
                className={cn(
                  "border-b border-line last:border-b-0 transition-colors duration-(--dur-fast)",
                  onRowClick && "cursor-pointer hover:bg-hover",
                )}
              >
                {columns.map((c) => (
                  <td
                    key={c.key}
                    className={cn(
                      "h-11 px-4 text-text-2",
                      c.align === "end" ? "text-end" : "text-start",
                      c.mono && "font-mono text-small tnum",
                    )}
                  >
                    {c.cell(r)}
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}
