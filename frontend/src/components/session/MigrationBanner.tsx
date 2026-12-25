// Switching a long chat to a model that runs elsewhere: the one question, and
// the quiet line shown while the earlier conversation is summarized.

import { clsx } from 'clsx';
import { useEffect, useId, useRef, useState, type ReactNode } from 'react';
import type { ActiveMigration, MigrationPreviewResponse, MigrationStrategy } from '../../api/types';
import { formatDuration, retryText, WAITING_FOR_SLOT } from '../../lib/format';
import { openSettingsSection } from '../../lib/openSettings';
import type { SummaryProgress } from '../../session/summaryProgress';
import { Button } from '../ui/primitives';
import { useNow } from './tools/SubagentRow';

export type SwitchStrategy = Extract<MigrationStrategy, 'as_is' | 'summarize'>;

export function MigrationBanner({
  active,
  preview,
  submitting = false,
  error = null,
  onConfirm,
  onDismiss,
  onCancel,
  summaryProgress = null,
  startedAt = null,
}: {
  /** A summary being written (takes precedence over the question). */
  active?: ActiveMigration | null;
  /** The question, when the chat is too long to switch silently. */
  preview?: MigrationPreviewResponse | null;
  submitting?: boolean;
  error?: string | null;
  onConfirm?: (strategy: SwitchStrategy) => void;
  onDismiss?: () => void;
  onCancel?: () => void;
  summaryProgress?: SummaryProgress | null;
  /** When the summary started (ms since epoch). */
  startedAt?: number | null;
}) {
  if (active) {
    return <SummaryLine headline={active.headline} progress={summaryProgress} startedAt={startedAt} onCancel={onCancel} />;
  }
  if (!preview) return null;
  return (
    <SwitchQuestion
      key={`${preview.to_key}:${preview.model_label}`}
      preview={preview}
      submitting={submitting}
      error={error}
      onConfirm={onConfirm}
      onDismiss={onDismiss}
    />
  );
}

function SummaryLine({
  headline,
  progress,
  startedAt,
  onCancel,
}: {
  headline: string;
  progress: SummaryProgress | null;
  startedAt: number | null;
  onCancel?: () => void;
}) {
  const now = useNow(startedAt !== null);
  const note = progress?.queued ? WAITING_FOR_SLOT : progress?.retry ? retryText(progress.retry) : null;
  return (
    <div className="shrink-0 px-4 pt-2 sm:px-8">
      <div data-testid="migration-banner-active" className="mx-auto flex w-full max-w-3xl items-center gap-2 text-xs text-muted">
        <span className="spinner-ring h-3 w-3 shrink-0 text-progress" aria-hidden />
        <span className="min-w-0 flex-1">
          <span role="status">{headline}</span>
          {startedAt !== null && (
            <>
              {' '}
              <span className="whitespace-nowrap tabular-nums text-faint">· {formatDuration(Math.max(0, now - startedAt))}</span>
            </>
          )}
          {note && <span className="block truncate text-warn">{note}</span>}
        </span>
        {onCancel && (
          <button
            type="button"
            onClick={onCancel}
            className="shrink-0 rounded-md px-2 py-1 font-medium transition-colors hover:bg-raised hover:text-fg touch:min-h-[44px] touch:px-3"
          >
            Cancel
          </button>
        )}
      </div>
    </div>
  );
}

/** The model's name without the id the daemon adds in brackets. */
function modelName(label: string): string {
  return label.replace(/ \([^()\s]*\/[^()\s]*\)$/, '');
}

function asIsText({ messages, carried, omitted }: MigrationPreviewResponse): string {
  if (omitted === 0) return 'Sends the whole conversation. Replies may be slower and cost more.';
  const older = omitted === 1 ? '1 older message is' : `${omitted} older messages are`;
  return `Sends the newest ${carried} of ${messages} messages. ${older} left out.`;
}

function SwitchQuestion({
  preview,
  submitting,
  error,
  onConfirm,
  onDismiss,
}: {
  preview: MigrationPreviewResponse;
  submitting: boolean;
  error: string | null;
  onConfirm?: (strategy: SwitchStrategy) => void;
  onDismiss?: () => void;
}) {
  const canSummarize = preview.summary_available;
  const [strategy, setStrategy] = useState<SwitchStrategy>(canSummarize ? 'summarize' : 'as_is');
  const titleId = useId();
  const selected = useRef<HTMLInputElement>(null);
  // The question replaces what Enter was about to do, so it takes the keyboard.
  useEffect(() => selected.current?.focus({ preventScroll: true }), []);

  const choice = (value: SwitchStrategy, title: ReactNode, text: string, disabled = false) => (
    <label
      className={clsx(
        'flex gap-2.5 rounded-lg border px-3 py-2 transition-colors has-[:focus-visible]:ring-2 has-[:focus-visible]:ring-accent/60',
        strategy === value ? 'border-accent/60 bg-accent/5' : 'border-border/60',
        disabled ? 'cursor-not-allowed opacity-60' : 'cursor-pointer hover:border-fg/30',
      )}
    >
      <input
        ref={strategy === value ? selected : undefined}
        type="radio"
        name={`${titleId}-strategy`}
        value={value}
        checked={strategy === value}
        disabled={disabled || submitting}
        onChange={() => setStrategy(value)}
        className="mt-1 shrink-0 accent-accent focus:outline-none"
      />
      <span className="min-w-0">
        <span className="block text-sm font-medium text-fg">{title}</span>
        <span className="block text-xs text-muted">{text}</span>
      </span>
    </label>
  );

  return (
    <div className="shrink-0 px-4 pt-2 sm:px-8">
      <form
        aria-labelledby={titleId}
        data-testid="migration-banner-preview"
        onSubmit={(event) => {
          event.preventDefault();
          if (!submitting) onConfirm?.(strategy);
        }}
        onKeyDown={(event) => {
          if (event.key === 'Escape' && !submitting) {
            event.stopPropagation();
            onDismiss?.();
          }
        }}
        className="mx-auto w-full max-w-3xl rounded-xl border border-border/60 bg-panel p-3"
      >
        <p id={titleId} className="text-sm font-medium text-fg">
          Switch to {modelName(preview.model_label)}
        </p>
        <p className="mt-0.5 text-xs text-muted">This chat is long. What should the new model get?</p>

        <div role="radiogroup" aria-labelledby={titleId} className="mt-2.5 grid gap-2 sm:grid-cols-2">
          {choice(
            'summarize',
            <>
              Summarize
              {canSummarize && <span className="ml-1.5 text-[11px] font-normal text-accent">Recommended</span>}
            </>,
            'A short summary of earlier messages, plus the latest ones. Takes a moment.',
            !canSummarize,
          )}
          {choice('as_is', 'Continue as is', asIsText(preview))}
        </div>

        {!canSummarize && (
          <p className="mt-2 text-xs text-muted">
            No model is set up to write summaries.{' '}
            <button type="button" onClick={() => openSettingsSection('models')} className="text-accent underline underline-offset-2">
              Open Settings
            </button>
          </p>
        )}
        {error && (
          <p role="alert" className="mt-2 text-xs text-danger">
            {error}
          </p>
        )}

        <div className="mt-2.5 flex items-center justify-end gap-2">
          <Button variant="ghost" onClick={onDismiss} disabled={submitting} className="!min-h-[34px] px-3 text-xs touch:!min-h-[44px]">
            Cancel
          </Button>
          <Button type="submit" variant="primary" disabled={submitting} className="!min-h-[34px] px-4 text-xs touch:!min-h-[44px]">
            {submitting ? 'Sending…' : 'Send'}
          </Button>
        </div>
      </form>
    </div>
  );
}
