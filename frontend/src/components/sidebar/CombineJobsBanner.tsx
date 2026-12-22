import { RotateCcw, TriangleAlert, X } from 'lucide-react';
import {
  combineStageLabel,
  isCombinePausedOrFailed,
  type CombineJobView,
} from '../../api/combine';
import { Spinner } from '../ui/primitives';

export interface CombineJobsBannerProps {
  jobs: readonly CombineJobView[];
  onResume?: (jobId: string) => void;
  onCancel?: (jobId: string) => void;
}

/**
 * Compact sidebar status banner showing any active, paused, or failed combine
 * jobs so progress and Resume/Cancel controls remain visible from any tab.
 */
export function CombineJobsBanner({
  jobs,
  onResume,
  onCancel,
}: CombineJobsBannerProps) {
  const visible = jobs.filter((j) => j.status !== 'done');
  if (visible.length === 0) return null;

  return (
    <div
      data-testid="combine-jobs-banner"
      className="shrink-0 space-y-1.5 px-2 pt-2 pb-1"
    >
      {visible.map((job) => {
        const pausedOrFailed = isCombinePausedOrFailed(job.status);
        const stage =
          job.status === 'summarizing' && job.total > 0
            ? `Combining ${job.completed}/${job.total}…`
            : combineStageLabel(job.status, job.completed, job.total);
        const pct =
          job.total > 0 ? Math.min(100, Math.round((job.completed / job.total) * 100)) : 0;

        return (
          <div
            key={job.job_id}
            className={[
              'rounded-lg px-2.5 py-2 text-[11.5px] ring-1',
              pausedOrFailed
                ? 'bg-danger/[0.08] text-fg ring-danger/25'
                : 'bg-fg/[0.035] text-fg ring-fg/[0.07]',
            ].join(' ')}
          >
            <div className="flex items-center gap-2">
              {pausedOrFailed ? (
                <TriangleAlert className="h-3.5 w-3.5 shrink-0 text-danger" aria-hidden />
              ) : (
                <Spinner className="h-3 w-3 shrink-0 text-progress" />
              )}
              <span className="min-w-0 flex-1 truncate font-medium">{stage}</span>
              <div className="flex shrink-0 items-center gap-1">
                {pausedOrFailed && onResume ? (
                  <button
                    type="button"
                    onClick={() => onResume(job.job_id)}
                    aria-label="Resume combine job"
                    title="Resume"
                    className="flex h-5 items-center gap-1 rounded bg-accent/15 px-1.5 text-[10.5px] font-medium text-accent transition-colors hover:bg-accent/25"
                  >
                    <RotateCcw className="h-2.5 w-2.5" />
                    Resume
                  </button>
                ) : null}
                {onCancel ? (
                  <button
                    type="button"
                    onClick={() => onCancel(job.job_id)}
                    aria-label="Cancel combine job"
                    title="Cancel & unlock"
                    className="flex h-5 w-5 items-center justify-center rounded text-muted transition-colors hover:bg-fg/10 hover:text-fg"
                  >
                    <X className="h-3 w-3" />
                  </button>
                ) : null}
              </div>
            </div>
            {pausedOrFailed && job.error ? (
              <p className="mt-1 truncate text-[10.5px] text-danger" title={job.error}>
                {job.error}
              </p>
            ) : (
              <div className="mt-1.5 h-1 w-full overflow-hidden rounded-full bg-fg/[0.08]">
                <div
                  className="h-full rounded-full bg-progress transition-all duration-300"
                  style={{ width: `${job.status === 'summarizing' ? Math.max(8, pct) : 100}%` }}
                />
              </div>
            )}
          </div>
        );
      })}
    </div>
  );
}
