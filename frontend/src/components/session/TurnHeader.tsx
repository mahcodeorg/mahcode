import { clsx } from 'clsx';
import { ChevronRight } from 'lucide-react';
import { formatDuration, type TurnStatus } from '../../session/turns';
import { useNow } from './tools/SubagentRow';

export interface TurnHeaderProps {
  status: TurnStatus;
  startedAt: number | null;
  durationMs: number | null;
  expanded: boolean;
  canToggle: boolean;
  onToggle: () => void;
}

function headerLabel(status: TurnStatus, durationMs: number | null): string {
  const formatted = durationMs !== null ? formatDuration(durationMs) : null;
  switch (status) {
    case 'running':
      return formatted !== null ? `Working for ${formatted}` : 'Working…';
    case 'completed':
      return formatted !== null ? `Worked for ${formatted}` : 'Worked';
    case 'interrupted':
      return formatted !== null ? `Interrupted after ${formatted}` : 'Interrupted';
    case 'failed':
      return formatted !== null ? `Failed after ${formatted}` : 'Failed';
  }
}

export function TurnHeader({
  status,
  startedAt,
  durationMs,
  expanded,
  canToggle,
  onToggle,
}: TurnHeaderProps) {
  const isRunning = status === 'running';
  const now = useNow(isRunning && startedAt !== null);
  const liveMs = isRunning && startedAt !== null ? Math.max(0, now - startedAt) : durationMs;
  const label = headerLabel(status, liveMs);

  const toneClass =
    status === 'failed'
      ? 'text-danger'
      : status === 'interrupted'
        ? 'text-muted'
        : 'text-faint';

  if (!canToggle || isRunning) {
    return (
      <div
        data-testid="turn-header"
        data-status={status}
        className={clsx('flex items-center gap-1.5 text-xs tabular-nums', toneClass)}
      >
        <span>{label}</span>
      </div>
    );
  }

  return (
    <button
      type="button"
      data-testid="turn-header"
      data-status={status}
      aria-expanded={expanded}
      onClick={onToggle}
      className={clsx(
        'group/turn inline-flex items-center gap-1 text-xs tabular-nums transition-colors',
        status === 'failed' ? 'text-danger hover:text-danger/80' : `${toneClass} hover:text-fg`,
      )}
    >
      <span>{label}</span>
      <ChevronRight
        aria-hidden
        className={clsx('h-3.5 w-3.5 transition-transform duration-150', expanded && 'rotate-90')}
      />
    </button>
  );
}
