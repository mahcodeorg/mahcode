import type { ContextGauge } from './sessionCardStats';
import { GAUGE_FILL, GAUGE_TEXT } from './sessionCardStyle';

/** Rounded context-usage bar. An unknown context renders a faint dotted track. */
export function GaugeBar({
  gauge,
  live = false,
  className = 'h-1 w-9',
}: {
  gauge: ContextGauge;
  /** Sweep a highlight over the fill while the session is working. */
  live?: boolean;
  className?: string;
}) {
  if (gauge.ratio === null) {
    return (
      <span
        aria-hidden
        data-testid="context-gauge-bar"
        className={`inline-block shrink-0 rounded-full border-t-2 border-dotted border-faint/50 ${className}`}
      />
    );
  }
  const width = Math.max(6, Math.round(gauge.ratio * 100));
  return (
    <span
      role="meter"
      aria-label="Context usage"
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={gauge.percent ?? 0}
      data-testid="context-gauge-bar"
      className={`relative inline-block shrink-0 overflow-hidden rounded-full bg-fg/10 ${className}`}
    >
      <span
        className={`gauge-fill absolute inset-y-0 left-0 rounded-full ${GAUGE_FILL[gauge.level]} ${live ? 'gauge-live' : ''}`}
        style={{ width: `${width}%` }}
      />
    </span>
  );
}

/** Context usage as a plain coloured percentage, e.g. `42%` (or `—` when unknown). */
export function SessionCardGauge({ gauge }: { gauge: ContextGauge }) {
  const unknown = gauge.used === null;
  return (
    <span
      className={`shrink-0 whitespace-nowrap tabular-nums ${unknown ? 'text-faint' : GAUGE_TEXT[gauge.level]}`}
      data-testid="context-gauge"
      data-level={gauge.level}
      title={`Context: ${gauge.detail}`}
    >
      {gauge.percentLabel}
    </span>
  );
}
