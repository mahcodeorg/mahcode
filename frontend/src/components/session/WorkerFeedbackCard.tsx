import { clsx } from 'clsx';
import { ArrowUpRight, Bot } from 'lucide-react';
import type { WorkerFeedback } from '../../lib/workerFeedback';
import { NoticeCard } from './NoticeCard';

export interface WorkerFeedbackCardProps {
  feedback: WorkerFeedback;
  time?: string | null;
  onOpenSession?: () => void;
  defaultExpanded?: boolean;
}

function outcomeBadgeClass(outcome: string): string {
  if (outcome === 'completed') {
    return 'border-success/30 bg-success/15 text-success';
  }
  if (outcome === 'faulted' || outcome === 'failed' || outcome === 'error') {
    return 'border-danger/30 bg-danger/15 text-danger';
  }
  if (outcome === 'running') {
    return 'border-working/30 bg-working/15 text-working-ink';
  }
  if (outcome.startsWith('needs input')) {
    return 'border-attention/30 bg-attention/15 text-attention';
  }
  return 'border-border bg-raised text-muted';
}

export function WorkerFeedbackCard({
  feedback,
  time,
  onOpenSession,
  defaultExpanded = false,
}: WorkerFeedbackCardProps) {
  const headerExtra = (
    <>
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
    </>
  );

  const rightExtra = (
    <span
      className={clsx(
        'inline-flex items-center rounded-full border px-2 py-0.5 text-[11px] font-medium leading-4',
        outcomeBadgeClass(feedback.outcome),
      )}
    >
      {feedback.outcome}
    </span>
  );

  return (
    <NoticeCard
      testId="worker-feedback-card"
      bodyTestId="worker-feedback-body"
      tone="worker"
      icon={<Bot className="h-3.5 w-3.5 shrink-0" aria-hidden />}
      badge="Worker"
      title={feedback.title}
      headerExtra={headerExtra}
      rightExtra={rightExtra}
      time={time}
      body={feedback.body}
      expandLabel="Show full report"
      defaultExpanded={defaultExpanded}
    />
  );
}
