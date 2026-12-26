// The chat-locking progress card of a long-running "the model is writing a
// summary" operation: engine-migration summarization and session handoff.
//
// It shows the stage and the elapsed time, not the summary text: all it needs
// survives a session switch or reload, and no percentage is made up.

import { clsx } from 'clsx';
import { TriangleAlert } from 'lucide-react';
import { formatDuration, retryText, WAITING_FOR_SLOT } from '../../lib/format';
import { summaryStage, type SummaryProgress, type SummaryStage } from '../../session/summaryProgress';
import { Button } from '../ui/primitives';
import { SummaryAnimation } from './SummaryAnimation';
import { useNow } from './tools/SubagentRow';
import { ErrorText } from '../ui/ErrorText';

/** One segment of the stage bar. Waiting and reasoning are not segments of their own. */
export interface SummaryStep {
  stage: 'reading' | 'writing' | 'finishing';
  label: string;
}

export const SUMMARY_STEPS: SummaryStep[] = [
  { stage: 'reading', label: 'Read' },
  { stage: 'writing', label: 'Write' },
];

export const STAGE_LABELS: Record<SummaryStage, string> = {
  waiting: 'Not started yet',
  reading: 'Reading the conversation',
  thinking: 'Thinking it through',
  writing: 'Writing the summary',
  finishing: 'Finishing up',
};

export interface SummaryProgressCardProps {
  /** Ready-to-render headline, e.g. "Summarizing with GLM-5 and migrating…". */
  headline: string;
  /** When the operation started (ms since epoch). */
  startedAt?: number;
  /** What the events said so far. */
  progress?: SummaryProgress | null;
  /** The caller knows the summary is done and the result is being applied. */
  finishing?: boolean;
  /** Stage names that differ for this operation. */
  labels?: Partial<Record<SummaryStage, string>>;
  /** Segments of the stage bar; an empty list shows one unlabelled segment. */
  steps?: SummaryStep[];
  /** Detail line when there is nothing more specific to say. */
  hint?: string;
  /** Note under the bar (e.g. a warning about cancelling mid-run). */
  footnote?: string;
  /** Failure message: the card switches to its error state. */
  error?: string | null;
  /** Label of the cancel button. */
  cancelLabel?: string;
  onCancel?: () => void;
  /** Dismiss button of the error state. */
  onDismiss?: () => void;
  /** Test hook. */
  testId?: string;
}

/** A rounded count of real output, or null while there is too little to mention. */
export function wordsText(words: number): string | null {
  if (words < 10) return null;
  const step = words < 1000 ? 10 : 100;
  return `About ${(Math.round(words / step) * step).toLocaleString('en-US')} words written`;
}

/**
 * Segments before the current one are full, the current one moves without
 * claiming how far it is.
 */
function StageBar({ steps, stage }: { steps: SummaryStep[]; stage: SummaryStage }) {
  const segments = steps.length > 0 ? steps : [null];
  const current = stage === 'thinking' ? 'reading' : stage;
  const active = steps.length > 0 ? steps.findIndex((s) => s.stage === current) : stage === 'waiting' ? -1 : 0;
  return (
    <div aria-hidden className="mt-3.5 flex gap-1.5">
      {segments.map((step, index) => {
        const state = index < active ? 'done' : index === active ? 'active' : 'pending';
        return (
          <div key={step?.stage ?? 'only'} data-step={step?.stage} data-state={state} className="min-w-0 flex-1">
            <div className={clsx('relative h-1 overflow-hidden rounded-full', state === 'done' ? 'bg-progress' : 'bg-fg/[0.08]')}>
              {state === 'active' ? <span className="stage-sweep absolute inset-0 rounded-full bg-progress" /> : null}
            </div>
            {step ? (
              <p
                className={clsx(
                  'mt-1 truncate text-[11px]',
                  state === 'active' ? 'font-medium text-fg' : state === 'done' ? 'text-muted' : 'text-faint',
                )}
              >
                {step.label}
              </p>
            ) : null}
          </div>
        );
      })}
    </div>
  );
}

/**
 * The shared "the model is working on your context" card.
 *
 * It renders a running state and an error state (plain border, message,
 * dismiss); callers stay free to phrase their own copy.
 */
export function SummaryProgressCard({
  headline,
  startedAt,
  progress,
  finishing = false,
  labels,
  steps = SUMMARY_STEPS,
  hint,
  footnote,
  error = null,
  cancelLabel = 'Cancel',
  onCancel,
  onDismiss,
  testId = 'summary-progress-card',
}: SummaryProgressCardProps) {
  const now = useNow(!error);

  if (error) {
    return (
      <div className="shrink-0 px-4 pt-2 sm:px-8">
        <div
          role="alert"
          data-testid={`${testId}-error`}
          className="mx-auto w-full max-w-3xl rounded-xl border border-danger/40 bg-panel px-5 py-4"
        >
          <div className="flex items-start gap-2.5">
            <TriangleAlert className="mt-0.5 h-4 w-4 shrink-0 text-danger" aria-hidden />
            <div className="min-w-0 flex-1">
              <p className="text-sm font-medium text-fg">{headline}</p>
              <p className="mt-1 text-xs text-danger">
                <ErrorText text={error} />
              </p>
            </div>
            {onDismiss ? (
              <Button
                variant="secondary"
                onClick={onDismiss}
                className="min-h-[34px] shrink-0 px-3 text-xs text-muted hover:text-fg"
              >
                Dismiss
              </Button>
            ) : null}
          </div>
        </div>
      </div>
    );
  }

  const stage: SummaryStage = finishing ? 'finishing' : summaryStage(progress);
  const label = labels?.[stage] ?? STAGE_LABELS[stage];
  const elapsed = startedAt !== undefined ? formatDuration(Math.max(0, now - startedAt)) : null;
  const queued = stage === 'waiting';
  const retry = queued || finishing ? null : progress?.retry;
  const detail = queued
    ? WAITING_FOR_SLOT
    : retry
      ? retryText(retry)
      : ((stage === 'writing' ? wordsText(progress?.words ?? 0) : null) ?? hint ?? '');
  // Only stage changes and retries are announced, not the clock or the count.
  const announcement = `${headline} ${label}${retry ? `. Retry ${retry.attempt} of ${retry.max_retries}` : ''}`;

  return (
    <div className="shrink-0 px-4 pt-2 sm:px-8">
      <div
        data-testid={testId}
        data-stage={stage}
        className="mx-auto w-full max-w-3xl rounded-xl border border-border snake-border snake-border-glow shadow-sm"
      >
        <div className="relative overflow-hidden rounded-[10.5px] bg-panel px-4 py-3.5 sm:px-5 sm:py-4">
          <p role="status" aria-live="polite" className="sr-only">
            {announcement}
          </p>
          <div className="flex items-center gap-3 sm:gap-4">
            <SummaryAnimation stage={stage} className="h-12 w-12 shrink-0 sm:h-14 sm:w-14" />
            <div className="min-w-0 flex-1">
              <p className="text-[15px] font-medium leading-snug text-fg">{headline}</p>
              <p className="mt-1 flex min-w-0 items-baseline gap-2 text-[13px] text-fg">
                <span key={stage} data-testid={`${testId}-stage`} className="stage-in min-w-0 truncate">
                  {label}
                </span>
                {elapsed ? <span className="shrink-0 text-xs tabular-nums text-faint">{elapsed}</span> : null}
              </p>
              <p
                data-testid={queued ? `${testId}-queued` : retry ? `${testId}-retry` : `${testId}-detail`}
                title={retry ? retry.error : detail}
                className={clsx('mt-0.5 h-4 truncate text-xs leading-4', queued || retry ? 'text-warn' : 'text-muted')}
              >
                {detail}
              </p>
            </div>
          </div>

          <StageBar steps={steps} stage={stage} />

          <div className="mt-2.5 flex items-center justify-between gap-3">
            <span className="min-w-0 text-[11px] text-faint">
              {footnote ?? 'The chat is locked until this finishes.'}
            </span>
            {onCancel ? (
              <Button
                variant="secondary"
                onClick={onCancel}
                className="min-h-[34px] shrink-0 px-3 text-xs text-muted hover:text-fg"
              >
                {cancelLabel}
              </Button>
            ) : null}
          </div>
        </div>
      </div>
    </div>
  );
}
