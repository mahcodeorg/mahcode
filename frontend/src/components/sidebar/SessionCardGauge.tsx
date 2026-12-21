import type { ContextGauge, GaugeLevel } from './sessionCardStats';

const FILL: Record<GaugeLevel, string> = {
  ok: 'bg-fg/45',
  warn: 'bg-warn',
  danger: 'bg-danger',
};

const TEXT: Record<GaugeLevel, string> = {
  ok: 'text-muted',
  warn: 'text-warn',
  danger: 'text-danger',
};

/** Thin context-usage bar. An unknown context renders a faint dashed track. */
export function GaugeBar({
  gauge,
  live = false,
  className = 'h-[3px] w-9',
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
        className={`inline-block shrink-0 rounded-full border-t border-dashed border-faint/60 ${className}`}
      />
    );
  }
  const width = Math.max(4, Math.round(gauge.ratio * 100));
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
        className={`gauge-fill absolute inset-y-0 left-0 rounded-full ${FILL[gauge.level]} ${live ? 'gauge-live' : ''}`}
        style={{ width: `${width}%` }}
      />
    </span>
  );
}

/**
 * Bar plus percentage, e.g. `▬▬ 42%` (or `ctx —`). The text never truncates;
 * the token detail is a separate line-2 item that drops out first.
 */
export function SessionCardGauge({ gauge, live = false }: { gauge: ContextGauge; live?: boolean }) {
  const unknown = gauge.used === null;
  return (
    <span
      className={`flex shrink-0 items-center gap-1.5 ${unknown ? 'text-faint' : TEXT[gauge.level]}`}
      data-testid="context-gauge"
      data-level={gauge.level}
      title={`Context: ${gauge.detail}`}
    >
      <GaugeBar gauge={gauge} live={live} className="h-[3px] w-7" />
      <span className="whitespace-nowrap font-mono tabular-nums">{gauge.percentLabel}</span>
    </span>
  );
}
