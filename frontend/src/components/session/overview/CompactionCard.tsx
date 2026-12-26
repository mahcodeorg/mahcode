// The Overview's card for a running compaction: what stage the summary is at,
// for how long, and why it waits. The chat stays usable meanwhile.

import { clsx } from 'clsx';
import { ChevronRight } from 'lucide-react';
import { useRef } from 'react';
import { formatDuration, retryText, WAITING_FOR_SLOT } from '../../../lib/format';
import { summaryStage, type SummaryProgress } from '../../../session/summaryProgress';
import { SummaryAnimation } from '../SummaryAnimation';
import { STAGE_LABELS, wordsText } from '../SummaryProgressCard';
import { useNow } from '../tools/SubagentRow';
import { SlideIn } from './SlideIn';

/** A running compaction, as the Overview shows it. */
export interface CompactionView {
  /** When it started (ms since epoch); null until known. */
  since: number | null;
  progress: SummaryProgress | null;
}

export function CompactionCard({
  compaction,
  onOpen,
}: {
  compaction: CompactionView | null;
  onOpen?: () => void;
}) {
  // Keeps its last content while it closes.
  const shown = useRef<CompactionView>({ since: null, progress: null });
  if (compaction) shown.current = compaction;
  const stage = summaryStage(compaction?.progress);
  return (
    <>
      <span role="status" className="sr-only">
        {compaction ? `Compacting context. ${STAGE_LABELS[stage]}` : ''}
      </span>
      <SlideIn visible={compaction !== null}>
        <Card {...shown.current} running={compaction !== null} onOpen={onOpen} />
      </SlideIn>
    </>
  );
}

function Card({
  since,
  progress,
  running,
  onOpen,
}: CompactionView & { running: boolean; onOpen?: () => void }) {
  const now = useNow(running);
  const stage = summaryStage(progress);
  const waiting = stage === 'waiting';
  const retry = waiting ? null : progress?.retry;
  const note = waiting ? WAITING_FOR_SLOT : retry ? retryText(retry) : null;
  const words = stage === 'writing' ? wordsText(progress?.words ?? 0) : null;
  const lively = note === null;

  const content = (
    <>
      <SummaryAnimation stage={stage} className="h-9 w-9 shrink-0" />
      <div className="min-w-0 flex-1">
        <p className="flex items-baseline justify-between gap-2 text-[12px] font-medium text-fg">
          <span className={clsx('min-w-0 truncate', lively ? 'shimmer-progress' : 'text-muted')}>
            Compacting context…
          </span>
          {since !== null ? (
            <span
              data-testid="compaction-elapsed"
              className="shrink-0 text-[11px] font-normal tabular-nums text-faint"
            >
              {formatDuration(Math.max(0, now - since))}
            </span>
          ) : null}
        </p>
        <p key={stage} className="stage-in mt-0.5 truncate text-[11px] text-muted">
          {STAGE_LABELS[stage]}
        </p>
        {note ? (
          <p title={retry ? retry.error : note} className="truncate text-[11px] text-warn">
            {note}
          </p>
        ) : (
          <p className="truncate text-[11px] text-faint">
            {words ?? 'Recent messages are kept as they are.'}
          </p>
        )}
      </div>
      {onOpen ? (
        <ChevronRight
          className="h-3.5 w-3.5 shrink-0 text-faint transition-transform group-hover:translate-x-0.5 group-hover:text-muted"
          aria-hidden
        />
      ) : null}
    </>
  );

  return (
    <div className="p-1.5">
      <div
        data-testid="compaction-card"
        data-stage={stage}
        className={clsx(
          'relative rounded-xl border',
          lively ? 'snake-border snake-border-glow context-card-glow' : 'border-border p-[1.5px]',
        )}
      >
        <div className="relative rounded-[10.5px] bg-panel">
          {onOpen ? (
            <button
              type="button"
              onClick={onOpen}
              aria-label="Inspect live compaction"
              title="Inspect live compaction"
              className="group flex w-full items-center gap-2.5 rounded-[10.5px] px-3 py-2.5 text-left transition-colors hover:bg-fg/[0.03] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[rgb(var(--accent))]"
            >
              {content}
            </button>
          ) : (
            <div className="flex items-center gap-2.5 px-3 py-2.5">{content}</div>
          )}
        </div>
      </div>
    </div>
  );
}
