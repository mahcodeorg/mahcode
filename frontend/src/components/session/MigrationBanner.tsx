import { clsx } from 'clsx';
import { ArrowRightLeft, X } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import type { ActiveMigration, MigrationPreviewResponse, ModelInfo } from '../../api/types';
import { Button } from '../ui/primitives';
import { isNativeModel, ModelPicker } from './ModelPicker';
import type { SummaryProgress } from '../../session/summaryProgress';
import { SUMMARY_STEPS, SummaryProgressCard } from './SummaryProgressCard';

function pickDefaultSummaryModel(preview: MigrationPreviewResponse, nativeModels: ModelInfo[]): string | null {
  if (preview.remembered_model && nativeModels.some((m) => m.id === preview.remembered_model)) {
    return preview.remembered_model;
  }
  return nativeModels.find((m) => m.isActive)?.id ?? nativeModels[0]?.id ?? null;
}

export function MigrationBanner({
  active,
  preview,
  models,
  submitting = false,
  error = null,
  onConfirm,
  onDismiss,
  onCancel,
  summaryProgress = null,
  startedAt = null,
}: {
  /** Active in-progress migration (takes precedence over pre-switch preview). */
  active?: ActiveMigration | null;
  /** Pre-switch migration preview when the user selected a cross-engine model. */
  preview?: MigrationPreviewResponse | null;
  models: ModelInfo[];
  submitting?: boolean;
  error?: string | null;
  onConfirm?: (strategy: 'as_is' | 'summarize', summaryModel: string | null) => void;
  onDismiss?: () => void;
  onCancel?: () => void;
  /** Stage of the summary being written. */
  summaryProgress?: SummaryProgress | null;
  /** When the running migration started (ms since epoch). */
  startedAt?: number | null;
}) {
  const nativeModels = useMemo(() => models.filter(isNativeModel), [models]);
  const canSummarize = Boolean(preview?.summary_available && nativeModels.length > 0);
  const [strategy, setStrategy] = useState<'as_is' | 'summarize'>(() =>
    preview?.remembered === 'summarize' && canSummarize ? 'summarize' : 'as_is',
  );
  const [summaryModel, setSummaryModel] = useState<string | null>(() =>
    preview ? pickDefaultSummaryModel(preview, nativeModels) : null,
  );

  useEffect(() => {
    if (!preview) return;
    const summarizeAllowed = preview.summary_available && nativeModels.length > 0;
    setStrategy(preview.remembered === 'summarize' && summarizeAllowed ? 'summarize' : 'as_is');
    setSummaryModel(pickDefaultSummaryModel(preview, nativeModels));
  }, [preview, nativeModels]);

  if (active) {
    // Only a native target writes its summary where the card can follow it.
    const followable = active.strategy === 'summarize' && active.to_key === 'native';
    return (
      <SummaryProgressCard
        testId="migration-banner-active"
        headline={active.headline}
        labels={followable ? undefined : { reading: `Preparing context for ${active.to}` }}
        steps={followable ? SUMMARY_STEPS : []}
        hint={active.summary_model ? `Summarizing with ${active.summary_model}` : undefined}
        startedAt={startedAt ?? undefined}
        progress={summaryProgress}
        footnote="Cancelling mid-migration may leave the conversation partly moved."
        onCancel={onCancel}
      />
    );
  }

  if (!preview) return null;

  const confirmDisabled = submitting || (strategy === 'summarize' && !summaryModel);

  return (
    <div className="shrink-0 px-4 pt-2 sm:px-8">
      <div
        role="region"
        aria-label="Engine migration options"
        data-testid="migration-banner-preview"
        className="mx-auto w-full max-w-3xl rounded-xl border border-border/60 bg-panel px-4 py-3"
      >
        <div className="flex items-start justify-between gap-3">
          <div className="flex min-w-0 items-start gap-2.5">
            <ArrowRightLeft className="mt-0.5 h-4 w-4 shrink-0 text-accent" aria-hidden />
            <div className="min-w-0">
              <p className="text-sm font-medium text-fg">
                Moving this session from {preview.from} to {preview.to}.
              </p>
              {!preview.fits && (
                <p className="mt-0.5 text-xs text-muted">
                  {preview.messages} messages — {preview.carried} carried, {preview.omitted} too old to fit.
                </p>
              )}
            </div>
          </div>
          <button
            type="button"
            onClick={onDismiss}
            disabled={submitting}
            aria-label="Dismiss migration options"
            className="rounded-md p-1 text-muted hover:bg-raised hover:text-fg disabled:opacity-40"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div role="radiogroup" aria-label="Migration strategy" className="mt-3 space-y-2">
          <label className="flex cursor-pointer items-center gap-2.5 text-sm text-fg">
            <input
              type="radio"
              name="migration-strategy"
              value="as_is"
              checked={strategy === 'as_is'}
              disabled={submitting}
              onChange={() => setStrategy('as_is')}
              className="accent-accent"
            />
            <span>Continue as is</span>
          </label>

          <div className="flex flex-wrap items-center gap-2 text-sm">
            <label
              className={clsx(
                'flex items-center gap-2.5',
                canSummarize ? 'cursor-pointer text-fg' : 'cursor-not-allowed text-muted opacity-60',
              )}
            >
              <input
                type="radio"
                name="migration-strategy"
                value="summarize"
                checked={strategy === 'summarize'}
                disabled={!canSummarize || submitting}
                onChange={() => setStrategy('summarize')}
                className="accent-accent"
              />
              <span>Summarize with</span>
            </label>
            {canSummarize ? (
              <ModelPicker
                models={models}
                value={summaryModel}
                onChange={(id) => {
                  setSummaryModel(id);
                  setStrategy('summarize');
                }}
                nativeOnly
                placement="up"
                disabled={!canSummarize || submitting}
                className="min-w-0"
              />
            ) : (
              <span className="text-xs text-muted">No native model available to summarize with.</span>
            )}
          </div>
        </div>

        {error && (
          <p role="alert" className="mt-2 text-xs text-danger">
            {error}
          </p>
        )}

        <div className="mt-3 flex items-center justify-end gap-2">
          <Button
            variant="ghost"
            onClick={onDismiss}
            disabled={submitting}
            className="min-h-[34px] px-3 text-xs"
          >
            Cancel
          </Button>
          <Button
            variant="primary"
            onClick={() => onConfirm?.(strategy, strategy === 'summarize' ? summaryModel : null)}
            disabled={confirmDisabled}
            className="min-h-[34px] px-4 text-xs"
          >
            {submitting ? 'Applying…' : 'Next'}
          </Button>
        </div>
      </div>
    </div>
  );
}
