import { Tag } from "@/design";
import type { Pattern } from "./ipc.gen";
import { formatRate } from "./model";
import { useCrashT } from "./strings";

/** "Crashes are much more frequent with X" (SYSTEM.md 2.5 step 5). */
export function PatternLine({ pattern: p }: { pattern: Pattern }) {
  const { ct } = useCrashT();
  const name = p.label ?? p.value;
  return (
    <div className="flex flex-col gap-1">
      <span className="flex items-center gap-2">
        <Tag tone="warn" className="h-6">
          {ct(`pattern.factor.${p.factor}`)}
        </Tag>
        <span className="truncate text-body font-medium text-text">{name}</span>
      </span>
      <span className="text-small text-text-2">
        {ct("pattern.line", { rateWith: formatRate(p.rate_with), rateWithout: formatRate(p.rate_without), what: name })}
      </span>
    </div>
  );
}
