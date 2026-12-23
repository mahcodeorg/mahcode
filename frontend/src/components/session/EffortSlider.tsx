import { clsx } from 'clsx';
import { useRef, type KeyboardEvent, type PointerEvent } from 'react';
import type { ReasoningEffort } from '../../lib/models';

const SHORT: Record<ReasoningEffort, string> = { low: 'Low', medium: 'Med', high: 'High', xhigh: 'Max' };

/** Step index under a pointer x position on the track (nearest stop). */
export function stepAt(clientX: number, left: number, width: number, steps: number): number {
  if (steps <= 1 || width <= 0) return 0;
  const ratio = Math.min(1, Math.max(0, (clientX - left) / width));
  return Math.round(ratio * (steps - 1));
}

/**
 * Reasoning effort as a stepped slider: a pill track with a stop per effort,
 * filled up to a round thumb. Click or drag to a stop; arrow keys, Home and
 * End move one stop at a time.
 */
export function EffortSlider({
  efforts,
  value,
  onChange,
  className,
}: {
  efforts: readonly ReasoningEffort[];
  /** null = no effort chosen: no thumb until the user picks a stop. */
  value: ReasoningEffort | null;
  onChange: (effort: ReasoningEffort) => void;
  className?: string;
}) {
  const trackRef = useRef<HTMLDivElement>(null);
  const dragging = useRef(false);
  const index = value === null ? -1 : efforts.indexOf(value);
  const last = efforts.length - 1;
  const ratio = last > 0 ? Math.max(0, index) / last : 0;
  const text = value === null ? 'Default' : SHORT[value];

  const pick = (clientX: number) => {
    const rect = trackRef.current?.getBoundingClientRect();
    if (!rect) return;
    const next = efforts[stepAt(clientX, rect.left + 10, rect.width - 20, efforts.length)];
    if (next && next !== value) onChange(next);
  };
  const onPointerDown = (e: PointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    dragging.current = true;
    e.currentTarget.setPointerCapture?.(e.pointerId);
    e.currentTarget.focus();
    pick(e.clientX);
  };
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    let next = index;
    if (e.key === 'ArrowRight' || e.key === 'ArrowUp') next = Math.min(last, index + 1);
    else if (e.key === 'ArrowLeft' || e.key === 'ArrowDown') next = Math.max(0, index - 1);
    else if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = last;
    else return;
    e.preventDefault();
    e.stopPropagation();
    const effort = efforts[next];
    if (effort && effort !== value) onChange(effort);
  };

  return (
    <div className={clsx('flex items-center gap-3', className)}>
      <span className={clsx('shrink-0 text-xs font-medium text-fg', value === null ? 'w-11' : 'w-9')}>{text}</span>
      <div
        ref={trackRef}
        role="slider"
        tabIndex={0}
        aria-label="Reasoning effort"
        aria-valuemin={0}
        aria-valuemax={last}
        aria-valuenow={Math.max(0, index)}
        aria-valuetext={text}
        onPointerDown={onPointerDown}
        onPointerMove={(e) => dragging.current && pick(e.clientX)}
        onPointerUp={() => (dragging.current = false)}
        onPointerCancel={() => (dragging.current = false)}
        onKeyDown={onKeyDown}
        className="relative h-6 min-w-[140px] flex-1 cursor-pointer touch-none rounded-full bg-fg/[0.06] focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent"
      >
        {/* Stops sit on an inner rail inset by the thumb radius, so the ends line up with the pill's caps. */}
        <div className="pointer-events-none absolute inset-y-0 left-[10px] right-[10px]">
          {index >= 0 && (
            <div className="absolute inset-y-0 -left-[10px] rounded-full bg-accent/20" style={{ width: `calc(${ratio * 100}% + 20px)` }} />
          )}
          {efforts.map((effort, i) => (
            <span
              key={effort}
              aria-hidden
              className={clsx(
                'absolute top-1/2 h-1 w-1 -translate-x-1/2 -translate-y-1/2 rounded-full',
                i <= index ? 'bg-accent' : 'bg-faint/60',
              )}
              style={{ left: `${last > 0 ? (i / last) * 100 : 0}%` }}
            />
          ))}
          {index >= 0 && (
            <span
              aria-hidden
              data-thumb
              className="absolute top-1/2 h-[18px] w-[18px] -translate-x-1/2 -translate-y-1/2 rounded-full bg-accent shadow-md shadow-black/30 ring-2 ring-shell transition-[left] duration-150"
              style={{ left: `${ratio * 100}%` }}
            />
          )}
        </div>
      </div>
    </div>
  );
}
