import { Slider as RSlider } from "radix-ui";
import { RotateCcw } from "lucide-react";
import { useId } from "react";
import { cn } from "./cn";
import { IconButton } from "./Button";

interface SliderProps {
  value: number;
  onValueChange(v: number): void;
  min: number;
  max: number;
  step?: number;
  /** The range the game handles well — drawn as a green band (DESIGN.md §10). */
  safe?: [number, number];
  label?: string;
  id?: string;
}

const pct = (v: number, min: number, max: number) => ((v - min) / (max - min)) * 100;

export function Slider({ value, onValueChange, min, max, step = 1, safe, label, id }: SliderProps) {
  const outside = safe ? value < safe[0] || value > safe[1] : false;
  return (
    <RSlider.Root
      id={id}
      value={[value]}
      min={min}
      max={max}
      step={step}
      onValueChange={(v) => onValueChange(v[0])}
      aria-label={label}
      className="relative flex h-6 w-full cursor-pointer touch-none items-center select-none"
    >
      <RSlider.Track className="relative h-1.5 grow overflow-hidden rounded-full bg-line-strong">
        {safe && (
          <span
            aria-hidden
            className="absolute inset-y-0 bg-ok/25"
            style={{ insetInlineStart: `${pct(safe[0], min, max)}%`, width: `${pct(safe[1], min, max) - pct(safe[0], min, max)}%` }}
          />
        )}
        <RSlider.Range className={cn("absolute h-full rounded-full", outside ? "bg-warn" : "bg-accent")} />
      </RSlider.Track>
      <RSlider.Thumb
        className={cn(
          "block size-4 rounded-full border-2 bg-bg transition-[box-shadow] duration-(--dur-fast) ease-launch",
          outside
            ? "border-warn shadow-[0_0_0_4px_rgba(255,176,32,0.18)]"
            : "border-accent shadow-[0_0_0_4px_var(--color-accent-glow)]",
          "hover:shadow-[0_0_0_6px_var(--color-accent-glow)] focus-visible:outline-none",
        )}
      />
    </RSlider.Root>
  );
}

interface ValueEditorProps extends Omit<SliderProps, "id"> {
  label: string;
  defaultValue: number;
  unit?: string;
  resetLabel: string;
  outsideLabel: string;
  decimals?: number;
}

/** Label + live value + slider with safe band + reset (visual value editors). */
export function ValueEditor({ label, defaultValue, unit, resetLabel, outsideLabel, decimals = 0, ...slider }: ValueEditorProps) {
  const id = useId();
  const outside = slider.safe ? slider.value < slider.safe[0] || slider.value > slider.safe[1] : false;
  return (
    <div className="flex flex-col gap-2">
      <div className="flex items-center gap-3">
        <label htmlFor={id} className="flex-1 text-body font-medium text-text">
          {label}
        </label>
        {outside && <span className="text-small text-warn">{outsideLabel}</span>}
        <span className={cn("min-w-14 text-end font-mono text-body tnum", outside ? "text-warn" : "text-text")}>
          {slider.value.toFixed(decimals)}
          {unit && <span className="ms-0.5 text-text-3">{unit}</span>}
        </span>
        <IconButton
          label={resetLabel}
          disabled={slider.value === defaultValue}
          onClick={() => slider.onValueChange(defaultValue)}
          className="size-8"
        >
          <RotateCcw strokeWidth={1.75} />
        </IconButton>
      </div>
      <Slider id={id} {...slider} label={label} />
    </div>
  );
}
