// One progress card for every long-running "the model is writing a summary"
// operation: engine-migration summarization and session handoff.
//
// The card is deliberately larger than the old migration banner: it shows the
// live text the model produced so far, so the wait is legible.

import { clsx } from 'clsx';
import { Brain, TriangleAlert } from 'lucide-react';
import { useEffect, useRef } from 'react';
import type { ModelRetry } from '../../api/types';
import { formatDuration, retryText, WAITING_FOR_SLOT } from '../../lib/format';
import { Button, Spinner } from '../ui/primitives';
import { useNow } from './tools/SubagentRow';

export interface SummaryPreview {
  /** The summary text written so far. */
  text: string;
  /** The model's reasoning about the summary, shown until the text arrives. */
  thinking: string;
  /** Set while the request behind the preview waits to be repeated. */
  retry?: ModelRetry | null;
  /** Set while the request waits for a free slot. */
  queued?: boolean;
}

export interface SummaryProgressCardProps {
  /** Ready-to-render headline, e.g. "Summarizing with GLM-5 and migrating…". */
  headline: string;
  /** Short line under the headline: the current stage. */
  subline?: string;
  /** When the operation started (ms since epoch). */
  startedAt?: number;
  /** Live preview of the summary. */
  preview?: SummaryPreview | null;
  /** Note under the preview (e.g. a warning about cancelling mid-run). */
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

const EMPTY_PREVIEW: SummaryPreview = { text: '', thinking: '' };

/** The live summary text (or the model's reasoning until it arrives). */
export function SummaryPreviewBox({ preview, testId }: { preview: SummaryPreview; testId: string }) {
  const ref = useRef<HTMLPreElement>(null);
  // Follow the stream as it grows.
  useEffect(() => {
    if (ref.current) ref.current.scrollTop = ref.current.scrollHeight;
  }, [preview.text, preview.thinking]);

  return (
    <div className="mt-3 overflow-hidden rounded-lg border border-border bg-bg/60">
      {preview.queued ? (
        <p data-testid={`${testId}-queued`} className="border-b border-border px-3.5 py-1.5 text-xs text-warn">
          {WAITING_FOR_SLOT}
        </p>
      ) : preview.retry ? (
        <p
          data-testid={`${testId}-retry`}
          title={preview.retry.error}
          className="border-b border-border px-3.5 py-1.5 text-xs text-warn"
        >
          {retryText(preview.retry)}
        </p>
      ) : null}
      <pre
        ref={ref}
        data-testid={testId}
        className="scroll-thin max-h-56 min-h-[6rem] overflow-y-auto whitespace-pre-wrap px-3.5 py-3 font-mono text-xs leading-relaxed text-fg"
      >
        {!preview.text && preview.thinking ? (
          <span className="italic text-muted">{preview.thinking}</span>
        ) : preview.text ? (
          preview.text
        ) : (
          <span className="text-muted">{preview.queued ? 'Not started yet.' : 'Waiting for model response…'}</span>
        )}
      </pre>
    </div>
  );
}

/**
 * The shared "the model is working on your context" card.
 *
 * It renders three states: running (spinning purple border + live preview),
 * error (plain border, message, dismiss) and everything else is driven by the
 * props, so callers stay free to phrase their own copy.
 */
export function SummaryProgressCard({
  headline,
  subline,
  startedAt,
  preview,
  footnote,
  error = null,
  cancelLabel = 'Cancel',
  onCancel,
  onDismiss,
  testId = 'summary-progress-card',
}: SummaryProgressCardProps) {
  const now = useNow(!error);
  const elapsed = startedAt !== undefined ? formatDuration(Math.max(0, now - startedAt)) : null;
  const body = preview ?? EMPTY_PREVIEW;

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
              <p className="mt-1 text-xs text-danger">{error}</p>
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

  const showThinking = !body.text && Boolean(body.thinking);

  return (
    <div className="shrink-0 px-4 pt-2 sm:px-8">
      <div
        role="status"
        aria-live="polite"
        data-testid={testId}
        className="mx-auto w-full max-w-3xl rounded-xl border border-border snake-border snake-border-glow shadow-sm"
      >
        <div className="relative overflow-hidden rounded-[10.5px] bg-panel px-5 py-4 subagent-working">
          <div className="flex flex-wrap items-start justify-between gap-3">
            <div className="flex min-w-0 flex-1 items-start gap-3">
              <Spinner className="mt-1 h-4 w-4 shrink-0 text-progress" />
              <div className="min-w-0 flex-1">
                <p className="text-[15px] font-medium leading-snug text-fg">
                  <span className="shimmer-progress">{headline}</span>
                </p>
                <div className="mt-1.5 flex min-w-0 items-center gap-2 text-xs text-muted">
                  <Brain className="pulse-dot h-3.5 w-3.5 shrink-0 text-progress" aria-hidden />
                  <span className="shimmer-progress min-w-0 truncate">{subline}</span>
                  {elapsed ? <span className="shrink-0 tabular-nums text-faint">{elapsed}</span> : null}
                </div>
              </div>
            </div>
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

          <SummaryPreviewBox preview={body} testId={`${testId}-preview`} />

          <div className="mt-2 flex items-center justify-between gap-3 text-[11px] text-faint">
            <span className="min-w-0 truncate">
              {footnote ?? 'The chat is locked until this finishes.'}
            </span>
            <span className="shrink-0 tabular-nums">
              {showThinking
                ? 'Reasoning…'
                : body.text
                  ? `${body.text.length.toLocaleString()} chars`
                  : 'Waiting…'}
            </span>
          </div>
        </div>
      </div>
    </div>
  );
}

/** Wrapper used where the preview text must be tinted with the progress colour. */
export function ProgressPreviewText({ children, className }: { children: string; className?: string }) {
  return <span className={clsx('text-progress', className)}>{children}</span>;
}
