import { useTranslation } from "react-i18next";
import { cn } from "@/design";
import { peakIntensity, slotDayHour } from "./adapt";

/** 7 × 24 "busiest hours" grid from `HistoryView.peak` (local time, Monday first). */
export function PeakGrid({ peak, peakSlot }: { peak: (number | null)[]; peakSlot: number | null }) {
  const { t } = useTranslation();
  const level = peakIntensity(peak);
  const top = peakSlot != null ? slotDayHour(peakSlot) : null;
  return (
    <div className="flex flex-col gap-2">
      <div className="grid grid-cols-[auto_repeat(24,minmax(0,1fr))] gap-[3px]" dir="ltr">
        {Array.from({ length: 7 }, (_, day) => (
          <div key={day} className="contents">
            <span className="pe-2 text-micro text-text-3">{t(`srv.day.${day}`)}</span>
            {Array.from({ length: 24 }, (_, hour) => {
              const v = level[day * 24 + hour];
              return (
                <span
                  key={hour}
                  className={cn("h-3 rounded-[2px]", v == null ? "bg-hover" : "bg-accent")}
                  style={v == null ? undefined : { opacity: 0.12 + v * 0.88 }}
                />
              );
            })}
          </div>
        ))}
      </div>
      {top && <span className="text-small text-text-2">{t("srv.history.peakAt", { day: t(`srv.day.${top.day}`), hour: String(top.hour).padStart(2, "0") })}</span>}
    </div>
  );
}
