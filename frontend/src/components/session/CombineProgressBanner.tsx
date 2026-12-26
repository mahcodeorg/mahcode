import { RotateCcw, TriangleAlert, Unlock } from 'lucide-react';
import {
  combineStageLabel,
  isCombinePausedOrFailed,
  type ActiveCombine,
  type CombineJobView,
} from '../../api/combine';
import { retryText, WAITING_FOR_SLOT } from '../../lib/format';
import type { SummaryStage } from '../../session/summaryProgress';
import { Button } from '../ui/primitives';
import { SummaryAnimation } from './SummaryAnimation';
import { ErrorText } from '../ui/ErrorText';

export interface CombineProgressBannerProps {
  job: CombineJobView | ActiveCombine;
  onResume?: (jobId: string) => void;
  onCancel?: (jobId: string) => void;
}

function combineAnimation(status: string, queued: boolean): SummaryStage {
  if (queued) return 'waiting';
  return status === 'summarizing' || status === 'synthesizing' ? 'writing' : 'finishing';
}

/**
 * Live lock & progress banner rendered above the composer when the active
 * session is part of a running, paused, or failed combine job.
 */
export function CombineProgressBanner({
  job,
  onResume,
  onCancel,
}: CombineProgressBannerProps) {
  const pausedOrFailed = isCombinePausedOrFailed(job.status);
  const stage = combineStageLabel(job.status, job.completed, job.total);
  const retry = 'retry' in job ? job.retry : null;
  const queued = 'queued' in job && Boolean(job.queued);
  const pct =
    job.total > 0 ? Math.min(100, Math.round((job.completed / job.total) * 100)) : 0;

  if (pausedOrFailed) {
    return (
      <div className="shrink-0 px-4 pt-2 sm:px-8">
        <div
          role="alert"
          data-testid="combine-progress-banner-error"
          className="mx-auto w-full max-w-3xl rounded-xl bg-panel px-4 py-3.5 shadow-sm ring-1 ring-danger/35"
        >
          <div className="flex flex-wrap items-start gap-3">
            <TriangleAlert className="mt-0.5 h-4 w-4 shrink-0 text-danger" aria-hidden />
            <div className="min-w-0 flex-1">
              <p className="text-[13.5px] font-medium text-fg">
                {stage}
                {job.total > 0 ? (
                  <span className="ml-2 text-[12px] font-normal tabular-nums text-muted">
                    {job.completed}/{job.total}
                  </span>
                ) : null}
              </p>
              {job.error ? (
                <p className="mt-0.5 text-xs text-danger">
                  <ErrorText text={job.error} />
                </p>
              ) : (
                <p className="mt-0.5 text-xs text-muted">
                  This session is locked until the combine job is resumed or cancelled.
                </p>
              )}
            </div>
            <div className="flex shrink-0 items-center gap-2">
              {onResume ? (
                <Button
                  type="button"
                  onClick={() => onResume(job.job_id)}
                  className="min-h-[32px] px-3 text-xs"
                >
                  <RotateCcw className="h-3.5 w-3.5" />
                  Resume
                </Button>
              ) : null}
              {onCancel ? (
                <Button
                  type="button"
                  variant="secondary"
                  onClick={() => onCancel(job.job_id)}
                  className="min-h-[32px] px-3 text-xs text-muted hover:text-fg"
                >
                  <Unlock className="h-3.5 w-3.5" />
                  Cancel &amp; unlock
                </Button>
              ) : null}
            </div>
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className="shrink-0 px-4 pt-2 sm:px-8">
      <div
        role="status"
        aria-live="polite"
        data-testid="combine-progress-banner"
        className="mx-auto w-full max-w-3xl rounded-xl bg-panel px-4 py-3.5 shadow-sm ring-1 ring-fg/[0.08]"
      >
        <div className="flex flex-wrap items-center gap-3">
          <SummaryAnimation stage={combineAnimation(job.status, queued)} className="h-8 w-8 shrink-0 sm:h-12 sm:w-12" />
          <div className="min-w-[12rem] flex-1">
            <div className="flex items-center gap-2">
              <p className="text-[13.5px] font-medium text-fg">
                <span className="shimmer-progress">{stage}</span>
              </p>
              {job.total > 0 && job.status === 'summarizing' ? (
                <span className="text-[11.5px] tabular-nums text-faint">{pct}%</span>
              ) : null}
            </div>
            {queued ? (
              <p className="mt-1 text-xs text-warn">{WAITING_FOR_SLOT}</p>
            ) : retry ? (
              <p title={retry.error} className="mt-1 text-xs text-warn">
                {retryText(retry)}
              </p>
            ) : null}
            <div className="mt-2 h-1.5 w-full overflow-hidden rounded-full bg-fg/[0.07]">
              <div
                className="h-full rounded-full bg-progress transition-all duration-300"
                style={{ width: `${job.status === 'summarizing' ? Math.max(8, pct) : 100}%` }}
              />
            </div>
            <p className="mt-1.5 text-[11.5px] text-muted">
              This session is locked while combining completes.
            </p>
          </div>
          {onCancel ? (
            <Button
              type="button"
              variant="secondary"
              onClick={() => onCancel(job.job_id)}
              className="min-h-[32px] shrink-0 px-3 text-xs text-muted hover:text-fg"
            >
              <Unlock className="h-3.5 w-3.5" />
              Cancel &amp; unlock
            </Button>
          ) : null}
        </div>
      </div>
    </div>
  );
}
