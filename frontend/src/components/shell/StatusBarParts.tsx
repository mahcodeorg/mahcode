import { clsx } from 'clsx';
import type { RelayStatus } from '../../api/http';
import type { QuotaMeter, QuotaMeterTone } from './quotaMeter';

const TEXT: Record<QuotaMeterTone, string> = { ok: 'text-muted', warn: 'text-warn', danger: 'text-danger' };
const FILL: Record<QuotaMeterTone, string> = { ok: 'bg-accent', warn: 'bg-warn', danger: 'bg-danger' };

/** Tiny provider meter: label, 32 px bar and used percent; tooltip carries the reset time. */
export function QuotaMeterChip({ meter }: { meter: QuotaMeter }) {
  return (
    <span className={clsx('inline-flex items-center gap-1', TEXT[meter.tone])} title={meter.tooltip}>
      <span>{meter.label}</span>
      <span
        role="progressbar"
        aria-label={`${meter.label} quota used`}
        aria-valuenow={Math.round(meter.fraction * 100)}
        aria-valuemin={0}
        aria-valuemax={100}
        className="h-1 w-8 overflow-hidden rounded-full bg-border/60"
      >
        <span className={clsx('block h-full rounded-full', FILL[meter.tone])} style={{ width: meter.percent }} />
      </span>
      <span className="font-mono tabular-nums">{meter.percent}</span>
    </span>
  );
}

export function relayTone(state: RelayStatus['state']): 'ok' | 'warn' | 'danger' {
  if (state === 'online') return 'ok';
  if (state === 'connecting') return 'warn';
  return 'danger';
}

const RELAY_TEXT = { ok: 'text-success', warn: 'text-warn', danger: 'text-danger' } as const;

export function RelayChip({ status }: { status: RelayStatus }) {
  const tone = relayTone(status.state);
  return (
    <span
      className={clsx('inline-flex items-center gap-1', RELAY_TEXT[tone])}
      title={status.last_error ? `Relay ${status.state}: ${status.last_error}` : `Relay ${status.state}`}
    >
      <span>relay</span>
      <span>{status.state === 'credential_rejected' ? 'rejected' : status.state}</span>
    </span>
  );
}

export function ProcessCount({ count }: { count: number }) {
  return (
    <span className="inline-flex items-center gap-1 text-working" title={`${count} background process${count === 1 ? '' : 'es'} running`}>
      <span>processes</span>
      <span className="font-mono tabular-nums">{count}</span>
    </span>
  );
}
