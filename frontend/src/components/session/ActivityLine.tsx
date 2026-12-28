import { clsx } from 'clsx';
import { ChevronRight } from 'lucide-react';
import { useContext, useEffect, useId, useRef, useState } from 'react';
import { deriveActivity, type ActivitySource } from '../../session/activity';
import { formatDuration, formatTokens } from '../../lib/format';
import { ActivityDetails } from './ActivityDetails';
import { SessionStoreContext } from './sessionStoreContext';
import { useNow } from './tools/SubagentRow';

/**
 * One quiet grey line at the bottom of a running transcript saying what the
 * agent is doing right now (`Thinking… 12s`, `Running command · cargo test… 1m 03s`).
 * A line that stands for running calls or processes opens to show them in full.
 */
export function ActivityLine({
  source,
  running,
  onOpenCompaction,
}: {
  source: ActivitySource;
  running: boolean;
  onOpenCompaction?: () => void;
}) {
  const store = useContext(SessionStoreContext);
  const latest = store ? store.getState() : null;
  const liveSource: ActivitySource = latest
    ? {
        ...latest,
        compacting: latest.compacting || source.compacting,
        ...(source.processes ? { processes: source.processes } : {}),
      }
    : source;
  const now = useNow(
    running ||
      Boolean(liveSource.compacting) ||
      (source.processes ?? []).some((p) => p.status === 'running'),
  );
  const activity = deriveActivity(liveSource, running || Boolean(liveSource.compacting), now);
  const ids = [...(activity?.cards ?? []).map((c) => c.callId), ...(activity?.processes ?? []).map((p) => p.id)];
  // Open for the calls that were running when it was opened, so it closes with them.
  const [openFor, setOpenFor] = useState<string[]>([]);
  const open = ids.some((id) => openFor.includes(id));
  const detailsId = useId();
  const rootRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    // Only on opening: the details appear below the line, past the bottom edge.
    if (open) rootRef.current?.lastElementChild?.scrollIntoView?.({ block: 'nearest' });
  }, [open]);
  if (!activity) return null;
  const quiet = activity.kind === 'quiet';
  const background = activity.kind === 'background';
  const elapsed = activity.since !== null ? formatDuration(now - activity.since) : null;
  const more = background || activity.detail?.endsWith('…') ? '' : '…';
  const text = `${activity.label}${activity.detail ? ` · ${activity.detail}` : ''}${more}`;
  // Read out once per change: the seconds in a quiet or retry line are left out.
  const announced = quiet || activity.kind === 'retry' ? activity.label : text;
  const expandable = ids.length > 0;
  const compactingClickable = activity.kind === 'compacting' && Boolean(onOpenCompaction);
  const line = (
    <>
      <span aria-hidden className={clsx('h-1.5 w-1.5 shrink-0 rounded-full', quiet ? 'bg-faint' : 'pulse-dot bg-working')} />
      <span aria-hidden={!expandable || undefined} className={clsx('min-w-0 truncate', !quiet && !background && 'shimmer-text')}>
        {text}
      </span>
      {expandable && <ChevronRight aria-hidden className={clsx('h-3.5 w-3.5 shrink-0 text-faint transition', open && 'rotate-90')} />}
      {(elapsed !== null || activity.tokens !== undefined) && (
        <span aria-hidden className="shrink-0 tabular-nums text-faint">
          {elapsed}
          {activity.tokens !== undefined && `${elapsed !== null ? ' · ' : ''}~${formatTokens(activity.tokens)} tok`}
        </span>
      )}
    </>
  );
  const row = 'flex min-w-0 max-w-full items-center gap-2';
  return (
    <div ref={rootRef} data-testid="activity-line" data-kind={activity.kind} className="mt-5 min-w-0 text-[13px] leading-5 text-muted">
      <span role="status" className="sr-only">
        {announced}
      </span>
      {expandable ? (
        <button
          type="button"
          aria-expanded={open}
          aria-controls={open ? detailsId : undefined}
          aria-label={announced}
          onClick={() => setOpenFor(open ? [] : ids)}
          className={clsx(row, '-mx-1 rounded px-1 text-left hover:bg-raised/60 touch:min-h-[32px]')}
        >
          {line}
        </button>
      ) : compactingClickable ? (
        <button
          type="button"
          aria-label="Inspect live compaction"
          title="Inspect live compaction"
          onClick={onOpenCompaction}
          className={clsx(row, '-mx-1 cursor-pointer rounded px-1 text-left transition-colors hover:bg-raised/60 hover:text-fg focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[rgb(var(--accent))] touch:min-h-[32px]')}
        >
          {line}
        </button>
      ) : (
        <div className={row}>{line}</div>
      )}
      {open && <ActivityDetails id={detailsId} activity={activity} now={now} />}
    </div>
  );
}
