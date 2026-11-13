// Debounced server preview of a schedule: description + next run times.

import { useEffect, useRef, useState } from 'react';
import type { Schedule, SchedulePreview } from '../../api/automationTypes';
import { ApiError, type ApiClient } from '../../api/http';
import { automationErrorMessage, isAutomationsUnsupported } from '../../lib/automations/errors';

export const PREVIEW_DEBOUNCE_MS = 300;

export type PreviewState =
  | { kind: 'idle' }
  | { kind: 'loading'; last: SchedulePreview | null }
  | { kind: 'ready'; preview: SchedulePreview }
  | { kind: 'failed'; error: string; unsupported: boolean; status: number };

export function useSchedulePreview(api: ApiClient, schedule: Schedule | null): PreviewState {
  const [state, setState] = useState<PreviewState>({ kind: 'idle' });
  const seq = useRef(0);
  const key = schedule ? JSON.stringify(schedule) : '';

  useEffect(() => {
    const id = ++seq.current;
    if (!schedule) {
      setState({ kind: 'idle' });
      return;
    }
    setState((current) => ({ kind: 'loading', last: current.kind === 'ready' ? current.preview : current.kind === 'loading' ? current.last : null }));
    const timer = setTimeout(() => {
      api
        .previewSchedule(schedule)
        .then((preview) => {
          if (id === seq.current) setState({ kind: 'ready', preview });
        })
        .catch((error: unknown) => {
          if (id !== seq.current) return;
          setState({
            kind: 'failed',
            error: automationErrorMessage(error),
            unsupported: isAutomationsUnsupported(error),
            status: error instanceof ApiError ? error.status : 0,
          });
        });
    }, PREVIEW_DEBOUNCE_MS);
    return () => clearTimeout(timer);
    // `key` captures the schedule's content; the object identity changes every render.
  }, [api, key]);

  return state;
}

/** True when the preview says the schedule is invalid (Save must stay disabled). */
export function previewBlocksSave(state: PreviewState): boolean {
  // A 400 means the daemon rejected the schedule; network errors do not block.
  return (state.kind === 'ready' && !state.preview.valid) || (state.kind === 'failed' && state.status === 400);
}
