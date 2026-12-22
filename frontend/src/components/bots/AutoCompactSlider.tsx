import { clsx } from 'clsx';
import { DEFAULT_AUTO_COMPACT_TOKENS } from '../../api/bots';
import { formatTokenCount } from './botVisuals';

export const AUTO_COMPACT_MIN = 100_000;
export const AUTO_COMPACT_MAX = 900_000;
export const AUTO_COMPACT_STEP = 100_000;

/** Clamp and snap an auto-compact token threshold to the 100k–900k slider grid. */
export function snapAutoCompactTokens(value: number | null | undefined): number {
  if (value == null || !Number.isFinite(value) || value <= 0) {
    return DEFAULT_AUTO_COMPACT_TOKENS;
  }
  const clamped = Math.min(AUTO_COMPACT_MAX, Math.max(AUTO_COMPACT_MIN, value));
  return Math.round(clamped / AUTO_COMPACT_STEP) * AUTO_COMPACT_STEP;
}

export interface AutoCompactSliderProps {
  id?: string;
  label?: string;
  value: number | null | undefined;
  onChange: (tokens: number) => void;
  disabled?: boolean;
  className?: string;
}

/**
 * Stepped range slider for choosing a bot's auto-compact token threshold
 * between 100k and 900k tokens in 100k increments.
 */
export function AutoCompactSlider({
  id = 'auto-compact-slider',
  label = 'Auto-compact threshold',
  value,
  onChange,
  disabled = false,
  className,
}: AutoCompactSliderProps) {
  const sliderValue = snapAutoCompactTokens(value);
  const hasRawValue = value != null && Number.isFinite(value) && value > 0;
  const offGrid = hasRawValue && value !== sliderValue;
  const displayValue = hasRawValue ? value : sliderValue;
  const pct = ((sliderValue - AUTO_COMPACT_MIN) / (AUTO_COMPACT_MAX - AUTO_COMPACT_MIN)) * 100;

  return (
    <div className={clsx('space-y-1.5', className)}>
      <div className="flex items-center justify-between gap-2">
        <label htmlFor={id} className="text-[11px] font-medium text-muted">
          {label}
        </label>
        <span className="text-[12px] font-semibold text-fg tabular-nums">
          {formatTokenCount(displayValue)} tokens
          {offGrid ? (
            <span className="ml-1 text-[10px] font-normal text-faint">
              (slider: {formatTokenCount(sliderValue)})
            </span>
          ) : null}
        </span>
      </div>

      <div className="relative flex items-center py-0.5">
        <div
          aria-hidden
          className="pointer-events-none absolute inset-x-0 h-1.5 rounded-full bg-fg/10"
        >
          <div
            className="h-full rounded-full bg-accent transition-[width] duration-75"
            style={{ width: `${pct}%` }}
          />
        </div>
        <input
          id={id}
          type="range"
          min={AUTO_COMPACT_MIN}
          max={AUTO_COMPACT_MAX}
          step={AUTO_COMPACT_STEP}
          value={sliderValue}
          disabled={disabled}
          aria-valuetext={`${formatTokenCount(sliderValue)} tokens`}
          onChange={(event) => {
            const parsed = Number.parseInt(event.target.value, 10);
            if (Number.isFinite(parsed)) {
              onChange(snapAutoCompactTokens(parsed));
            }
          }}
          className="relative z-10 h-5 w-full cursor-pointer appearance-none bg-transparent disabled:cursor-not-allowed disabled:opacity-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent focus-visible:ring-offset-2 focus-visible:ring-offset-[rgb(var(--panel))] [&::-moz-range-thumb]:h-4 [&::-moz-range-thumb]:w-4 [&::-moz-range-thumb]:rounded-full [&::-moz-range-thumb]:border-2 [&::-moz-range-thumb]:border-[rgb(var(--panel))] [&::-moz-range-thumb]:bg-accent [&::-moz-range-thumb]:shadow-sm [&::-webkit-slider-thumb]:h-4 [&::-webkit-slider-thumb]:w-4 [&::-webkit-slider-thumb]:appearance-none [&::-webkit-slider-thumb]:rounded-full [&::-webkit-slider-thumb]:border-2 [&::-webkit-slider-thumb]:border-[rgb(var(--panel))] [&::-webkit-slider-thumb]:bg-accent [&::-webkit-slider-thumb]:shadow-sm"
        />
      </div>

      <div className="flex items-center justify-between text-[10px] text-faint tabular-nums">
        <span>{formatTokenCount(AUTO_COMPACT_MIN)}</span>
        <span>{formatTokenCount(AUTO_COMPACT_MAX)}</span>
      </div>
    </div>
  );
}
