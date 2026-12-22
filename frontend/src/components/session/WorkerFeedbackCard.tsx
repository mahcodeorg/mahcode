import { clsx } from 'clsx';
import { ArrowUpRight, Bot, ChevronDown } from 'lucide-react';
import { useState, type MouseEvent } from 'react';
import type { WorkerFeedback } from '../../lib/workerFeedback';
import { Markdown } from './Markdown';

export interface WorkerFeedbackCardProps {
  feedback: WorkerFeedback;
  time?: string | null;
  onOpenSession?: () => void;
  defaultExpanded?: boolean;
}

function outcomeBadgeClass(outcome: string): string {
  switch (outcome) {
    case 'completed':
      return 'border-success/30 bg-success/15 text-success';
    case 'faulted':
    case 'failed':
    case 'error':
      return 'border-danger/30 bg-danger/15 text-danger';
    case 'running':
      return 'border-working/30 bg-working/15 text-working-ink';
    default:
      return 'border-border bg-raised text-muted';
  }
}

export function WorkerFeedbackCard({
  feedback,
  time,
  onOpenSession,
  defaultExpanded = false,
}: WorkerFeedbackCardProps) {
  const [expanded, setExpanded] = useState(defaultExpanded);
  const hasBody = feedback.body.length > 0;

  const toggle = () => {
    if (hasBody) setExpanded((prev) => !prev);
  };

  const handleCardClick = (e: MouseEvent<HTMLDivElement>) => {
    if (!hasBody) return;
    const target = e.target as HTMLElement | null;
    if (target?.closest('a, button')) return;
    if (typeof window !== 'undefined' && window.getSelection()?.toString()) return;
    toggle();
  };

  return (
    <div
      data-testid="worker-feedback-card"
      onClick={handleCardClick}
      className={clsx(
        'w-full overflow-hidden rounded-xl border border-border bg-panel text-left transition-colors',
        hasBody && 'cursor-pointer hover:border-fg/20',
      )}
    >
      <div className="flex flex-wrap items-center justify-between gap-x-2 gap-y-1.5 border-b border-border/70 px-3 py-2">
        <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
          <span className="inline-flex shrink-0 items-center gap-1.5 text-[11px] font-medium uppercase tracking-wide text-faint">
            <Bot className="h-3.5 w-3.5 text-muted" aria-hidden />
            Worker update
          </span>
          <span className="min-w-0 truncate text-[13px] font-semibold text-fg" title={feedback.title}>
            {feedback.title}
          </span>
          {onOpenSession ? (
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                onOpenSession();
              }}
              aria-label={`Open worker session ${feedback.title}`}
              title={`Open session ${feedback.sessionId}`}
              className="inline-flex shrink-0 items-center gap-0.5 rounded border border-border bg-surface px-1.5 py-0.5 font-mono text-[11px] text-muted transition-colors hover:border-fg/30 hover:text-fg"
            >
              <span>{feedback.shortId}</span>
              <ArrowUpRight className="h-3 w-3 shrink-0" aria-hidden />
            </button>
          ) : (
            <span
              className="shrink-0 rounded border border-border bg-surface px-1.5 py-0.5 font-mono text-[11px] text-muted"
              title={feedback.sessionId}
            >
              {feedback.shortId}
            </span>
          )}
          {feedback.workspace && (
            <span className="max-w-[12rem] truncate rounded border border-border/80 bg-raised/70 px-1.5 py-0.5 font-mono text-[11px] text-muted">
              {feedback.workspace}
            </span>
          )}
        </div>

        <div className="flex shrink-0 items-center gap-2">
          <span
            className={clsx(
              'inline-flex items-center rounded-full border px-2 py-0.5 text-[11px] font-medium leading-4',
              outcomeBadgeClass(feedback.outcome),
            )}
          >
            {feedback.outcome}
          </span>
          {time && <span className="text-[11px] tabular-nums text-faint">{time}</span>}
        </div>
      </div>

      {hasBody && (
        <>
          <div
            data-testid="worker-feedback-body"
            className={clsx(
              'relative px-3.5 py-2.5 text-muted',
              !expanded && 'max-h-[100px] overflow-hidden',
            )}
          >
            <Markdown text={feedback.body} className="text-[13.5px] leading-[1.55]" />
            {!expanded && (
              <div
                aria-hidden="true"
                className="pointer-events-none absolute inset-x-0 bottom-0 h-10 bg-gradient-to-t from-panel via-panel/80 to-transparent"
              />
            )}
          </div>

          <button
            type="button"
            onClick={toggle}
            aria-expanded={expanded}
            className="flex w-full items-center justify-between border-t border-border/60 bg-raised/40 px-3 py-1.5 text-[11px] font-medium text-muted transition-colors hover:bg-raised/80 hover:text-fg"
          >
            <span>{expanded ? 'Collapse' : 'Show full report'}</span>
            <ChevronDown
              className={clsx('h-3.5 w-3.5 transition-transform', expanded && 'rotate-180')}
              aria-hidden
            />
          </button>
        </>
      )}
    </div>
  );
}
