import { AlertCircle, CalendarClock } from 'lucide-react';
import { formatRunDateTime } from '../../lib/automations/nextRun';
import { browserTimeZone } from '../../lib/automations/zonedTime';
import { Spinner } from '../ui/primitives';
import type { PreviewState } from './useSchedulePreview';

/** Server description + next 5 runs in the schedule's zone (and local time when different). */
export function SchedulePreview({ state, timeZone }: { state: PreviewState; timeZone: string }) {
  const local = browserTimeZone();
  const showLocal = local !== timeZone;
  if (state.kind === 'idle') return null;

  if (state.kind === 'failed') {
    return (
      <div className="rounded-lg border border-border bg-raised/50 px-3 py-2.5 text-[12.5px] text-muted" aria-live="polite">
        {state.unsupported ? 'Preview unavailable: update the daemon to use automations.' : `Preview unavailable: ${state.error}`}
      </div>
    );
  }

  const preview = state.kind === 'ready' ? state.preview : state.last;
  if (!preview) {
    return (
      <div className="flex items-center gap-2 rounded-lg border border-border bg-raised/50 px-3 py-2.5 text-[12.5px] text-muted">
        <Spinner className="h-3.5 w-3.5" /> Checking schedule…
      </div>
    );
  }
  if (!preview.valid) {
    return (
      <div className="flex items-start gap-2 rounded-lg border border-danger/30 bg-danger/5 px-3 py-2.5 text-[12.5px] text-danger" role="alert">
        <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0" aria-hidden />
        {preview.error ?? 'This schedule is not valid'}
      </div>
    );
  }

  return (
    <div className="rounded-lg border border-border bg-raised/50 px-3 py-2.5" aria-live="polite">
      <div className="flex items-center gap-2 text-[13px] font-medium">
        <CalendarClock className="h-3.5 w-3.5 shrink-0 text-accent" aria-hidden />
        <span className="min-w-0 flex-1">{preview.description}</span>
        {state.kind === 'loading' && <Spinner className="h-3.5 w-3.5 text-muted" />}
      </div>
      {preview.next_runs.length > 0 ? (
        <table className="mt-2 w-full text-[12.5px]">
          <caption className="sr-only">Next runs</caption>
          {showLocal && (
            <thead>
              <tr className="text-left text-[11px] text-faint">
                <th className="pb-1 font-normal">{timeZone.replace(/_/g, ' ')}</th>
                <th className="pb-1 font-normal">Your time ({local.replace(/_/g, ' ')})</th>
              </tr>
            </thead>
          )}
          <tbody className="tabular-nums text-fg/85">
            {preview.next_runs.slice(0, 5).map((iso) => (
              <tr key={iso}>
                <td className="py-0.5 pr-3">{formatRunDateTime(iso, timeZone)}</td>
                {showLocal && <td className="py-0.5 text-muted">{formatRunDateTime(iso, local)}</td>}
              </tr>
            ))}
          </tbody>
        </table>
      ) : (
        <p className="mt-1 text-[12.5px] text-muted">No upcoming runs.</p>
      )}
    </div>
  );
}
