import { clsx } from 'clsx';
import { Eye } from 'lucide-react';
import { forwardRef } from 'react';
import { formatTokens } from '../../lib/format';
import type { ContextView, WatchdogStatus } from '../../session/telemetry';

const LEVEL_STROKE: Record<ContextView['level'], string> = {
  ok: 'stroke-accent',
  warn: 'stroke-warn',
  over: 'stroke-danger',
};

/** Small circular context meter with a tick where auto-compaction triggers. */
export function ContextRing({
  view,
  size = 18,
  tickReach = 2.5,
}: {
  view: ContextView;
  size?: number;
  /** How far the auto-compaction tick extends on each side of the ring. */
  tickReach?: number;
}) {
  const r = size / 2 - 2;
  const c = 2 * Math.PI * r;
  const filled = Math.min(1, view.ratio) * c;
  const tick = view.thresholdRatio;
  const angle = tick !== null ? tick * 2 * Math.PI - Math.PI / 2 : 0;
  const mid = size / 2;
  return (
    <svg width={size} height={size} viewBox={`0 0 ${size} ${size}`} aria-hidden className="shrink-0">
      <circle cx={mid} cy={mid} r={r} fill="none" strokeWidth={2.5} className="stroke-border" />
      <circle
        cx={mid}
        cy={mid}
        r={r}
        fill="none"
        strokeWidth={2.5}
        strokeLinecap="round"
        strokeDasharray={`${filled} ${c}`}
        transform={`rotate(-90 ${mid} ${mid})`}
        className={clsx(LEVEL_STROKE[view.level], 'transition-[stroke-dasharray] duration-500')}
      />
      {tick !== null && (
        <line
          x1={mid + Math.cos(angle) * (r - tickReach)}
          y1={mid + Math.sin(angle) * (r - tickReach)}
          x2={mid + Math.cos(angle) * (r + tickReach)}
          y2={mid + Math.sin(angle) * (r + tickReach)}
          strokeWidth={1.25}
          className="stroke-fg/60"
        />
      )}
    </svg>
  );
}

/** The ring with its percentage inside, or the token count when the window is unknown. */
function CompactMeter({ view, watchdog }: { view: ContextView; watchdog: WatchdogStatus | null }) {
  const tone = view.level === 'over' ? 'text-danger' : view.level === 'warn' ? 'text-warn' : undefined;
  return (
    <>
      {!view.percentKnown && view.used !== null ? (
        <span className="text-[11px] font-medium">{formatTokens(view.used)}</span>
      ) : (
        <>
          <ContextRing view={view} size={30} tickReach={1.25} />
          <span className={clsx('absolute text-[10px] font-semibold leading-none', tone)}>
            {view.percentKnown ? Math.round(view.ratio * 100) : '–'}
          </span>
        </>
      )}
      {watchdog?.enabled && (
        <Eye
          className={clsx('absolute right-0.5 top-0.5 h-3 w-3', watchdog.running ? 'pulse-dot text-accent' : 'text-faint')}
          aria-hidden
        />
      )}
    </>
  );
}

/** Header chip: ring + context %, prompt tokens, and a watchdog eye. */
export const TelemetryChip = forwardRef<
  HTMLButtonElement,
  {
    view: ContextView;
    watchdog: WatchdogStatus | null;
    compacting: boolean;
    open: boolean;
    onClick: () => void;
    /** Phones: a 44px square with the percentage inside the ring. */
    compact?: boolean;
  }
>(function TelemetryChip({ view, watchdog, compacting, open, onClick, compact = false }, ref) {
  const pct = view.percentKnown ? `${Math.round(view.ratio * 100)}%` : view.used === null ? '—' : null;
  const label = [
    view.percentLabel
      ? `Context ${view.percentLabel} used`
      : view.used !== null
        ? `${formatTokens(view.used)} tokens, context window unknown`
        : 'Context usage not reported yet',
    watchdog?.enabled
      ? `watchdog ${watchdog.running ? 'running' : 'on'}`
      : watchdog?.available
        ? 'watchdog off for this session'
        : null,
  ]
    .filter(Boolean)
    .join(', ');
  return (
    <button
      ref={ref}
      type="button"
      onClick={onClick}
      aria-expanded={open}
      aria-haspopup="dialog"
      aria-label={`Session telemetry: ${label}`}
      title={`Session telemetry (${label})`}
      className={clsx(
        compact
          ? 'relative flex h-11 w-11 shrink-0 items-center justify-center rounded-lg'
          : 'flex min-h-[36px] shrink-0 items-center gap-1.5 rounded-full px-2.5 text-xs',
        'tabular-nums text-muted transition-colors hover:bg-raised hover:text-fg',
        open && 'bg-raised text-fg',
      )}
    >
      {compact ? (
        <CompactMeter view={view} watchdog={watchdog} />
      ) : (
        <>
      {pct !== null && <ContextRing view={view} />}
      {pct !== null && (
        <span className={clsx(view.level === 'over' && 'text-danger', view.level === 'warn' && 'text-warn')}>{pct}</span>
      )}
      {view.used !== null && (
        <span className={clsx('text-faint', view.percentKnown && 'hidden sm:inline')}>{formatTokens(view.used)}</span>
      )}
      {compacting && <span className="text-accent">compacting</span>}
      {watchdog?.enabled && (
        <Eye className={clsx('h-3.5 w-3.5', watchdog.running ? 'pulse-dot text-accent' : 'text-faint')} aria-hidden />
      )}
        </>
      )}
    </button>
  );
});
