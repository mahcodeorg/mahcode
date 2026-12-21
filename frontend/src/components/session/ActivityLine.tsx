import { clsx } from 'clsx';
import { useContext } from 'react';
import { deriveActivity, type ActivitySource } from '../../session/activity';
import { formatDuration, formatTokens } from '../../lib/format';
import { SessionStoreContext } from './sessionStoreContext';
import { useNow } from './tools/SubagentRow';

/**
 * One quiet grey line at the bottom of a running transcript saying what the
 * agent is doing right now (`Thinking… 12s`, `Running Bash · cargo test… 1m 03s`).
 */
export function ActivityLine({ source, running }: { source: ActivitySource; running: boolean }) {
  const store = useContext(SessionStoreContext);
  const now = useNow(running || (source.processes ?? []).some((p) => p.status === 'running'));
  const latest = store ? store.getState() : null;
  const liveSource: ActivitySource = latest
    ? source.processes
      ? { ...latest, processes: source.processes }
      : latest
    : source;
  const activity = deriveActivity(liveSource, running, now);
  if (!activity) return null;
  const quiet = activity.kind === 'quiet';
  const background = activity.kind === 'background';
  const elapsed = activity.since !== null ? formatDuration(now - activity.since) : null;
  const text = `${activity.label}${activity.detail ? ` · ${activity.detail}` : ''}${background ? '' : '…'}`;
  return (
    <div data-testid="activity-line" data-kind={activity.kind} className="mt-5 flex min-w-0 items-center gap-2 text-[13px] leading-5 text-muted">
      <span aria-hidden className={clsx('h-1.5 w-1.5 shrink-0 rounded-full', quiet ? 'bg-faint' : 'pulse-dot bg-working')} />
      <span role="status" className={clsx('min-w-0 truncate', !quiet && !background && 'shimmer-text')}>
        {text}
      </span>
      {(elapsed !== null || activity.tokens !== undefined) && (
        <span aria-hidden className="shrink-0 tabular-nums text-faint">
          {elapsed}
          {activity.tokens !== undefined && `${elapsed !== null ? ' · ' : ''}~${formatTokens(activity.tokens)} tok`}
        </span>
      )}
    </div>
  );
}
