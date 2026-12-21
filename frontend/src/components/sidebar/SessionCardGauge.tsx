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

/**
 * Bar plus percentage, e.g. `▬▬ 42%` (or `—`). The text never truncates;
 * the token detail is a separate line-2 item that drops out first.
 */
export function SessionCardGauge({ gauge, live = false }: { gauge: ContextGauge; live?: boolean }) {
  const unknown = gauge.used === null;
  return (
    <span
      className={`flex shrink-0 items-center gap-1.5 ${unknown ? 'text-faint' : GAUGE_TEXT[gauge.level]}`}
      data-testid="context-gauge"
      data-level={gauge.level}
      title={`Context: ${gauge.detail}`}
    >
      <GaugeBar gauge={gauge} live={live} className="h-1 w-8" />
      <span className="whitespace-nowrap tabular-nums">{gauge.percentLabel}</span>
    </span>
  );
}
