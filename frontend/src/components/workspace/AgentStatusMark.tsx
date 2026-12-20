import { Check, CircleCheck, CircleHelp } from 'lucide-react';
import type { SessionUiState } from '../../api/workspaces';

export interface AgentStatusMarkProps {
  state: SessionUiState;
  size?: number;
  className?: string;
  title?: string;
}

const DEFAULT_LABELS: Record<SessionUiState, string> = {
  'needs-you': 'Needs attention',
  working: 'Working',
  failed: 'Failed',
  'done-unread': 'Completed (unread)',
  done: 'Done',
  idle: 'Idle',
};

/**
 * Status mark for sessions and workspace rollups (§3.5).
 * Uses neutral surfaces with status colors carrying the signal (§9).
 */
export function AgentStatusMark({
  state,
  size = 14,
  className = '',
  title,
}: AgentStatusMarkProps) {
  const label = title ?? DEFAULT_LABELS[state];
  const baseClass = `inline-flex shrink-0 items-center justify-center ${className}`.trim();

  switch (state) {
    case 'needs-you':
      return (
        <span className={baseClass} role="img" aria-label={label} title={label}>
          <CircleHelp size={size} className="text-orange-500 dark:text-orange-400" />
        </span>
      );
    case 'working':
      return (
        <span className={baseClass} role="img" aria-label={label} title={label}>
          <span
            style={{ width: size, height: size }}
            className="inline-block animate-spin rounded-full border-2 border-amber-500/25 border-t-amber-500 dark:border-yellow-400/25 dark:border-t-yellow-400"
          />
        </span>
      );
    case 'failed':
      return (
        <span className={baseClass} role="img" aria-label={label} title={label}>
          <span
            style={{ width: Math.max(6, Math.round(size * 0.57)), height: Math.max(6, Math.round(size * 0.57)) }}
            className="inline-block rounded-full bg-red-600 dark:bg-red-400"
          />
        </span>
      );
    case 'done-unread':
      return (
        <span className={baseClass} role="img" aria-label={label} title={label}>
          <CircleCheck size={size} className="text-emerald-700 dark:text-emerald-300" />
        </span>
      );
    case 'done':
      return (
        <span className={baseClass} role="img" aria-label={label} title={label}>
          <Check size={size} className="text-neutral-500 dark:text-neutral-400" />
        </span>
      );
    case 'idle':
    default:
      return (
        <span className={baseClass} role="img" aria-label={label} title={label}>
          <span
            style={{ width: Math.max(8, Math.round(size * 0.72)), height: Math.max(8, Math.round(size * 0.72)) }}
            className="inline-block rounded-full border border-neutral-400 dark:border-neutral-500"
          />
        </span>
      );
  }
}
