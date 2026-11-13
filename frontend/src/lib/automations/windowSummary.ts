// Explains exactly which run times an interval with active hours produces.

import { describeDays, isAllDays } from './days';
import { formatTime, intervalSeconds, type BuilderState } from './scheduleBuilder';

/** Start times (minutes since midnight) inside one day's active window. */
export function windowRunMinutes(state: Pick<BuilderState, 'every' | 'unit' | 'windowStart' | 'windowEnd'>): number[] {
  const step = intervalSeconds(state) / 60;
  if (!(step > 0) || state.windowEnd <= state.windowStart) return [];
  const runs: number[] = [];
  if (step < 60) {
    // `*/N h1-h2`: every N minutes within each hour of the window.
    for (let hour = state.windowStart; hour < state.windowEnd; hour++) {
      for (let minute = 0; minute < 60; minute += step) runs.push(hour * 60 + minute);
    }
  } else {
    // `0 h1-h2/N`: on the hour, every N hours from the window start.
    for (let hour = state.windowStart; hour < state.windowEnd; hour += step / 60) runs.push(hour * 60);
  }
  return runs;
}

const clock = (minutes: number) => formatTime(Math.floor(minutes / 60), minutes % 60);

/**
 * "First run 09:00, last run 16:30 (17:00 is the end, nothing starts then) · Weekdays".
 * Null when no window applies.
 */
export function describeWindow(state: BuilderState): string | null {
  if (state.mode !== 'interval' || !state.windowEnabled) return null;
  const runs = windowRunMinutes(state);
  if (runs.length === 0) return null;
  const end = state.windowEnd === 24 ? '24:00' : clock(state.windowEnd * 60);
  const first = clock(runs[0]!);
  const last = clock(runs[runs.length - 1]!);
  const list = runs.length <= 6 ? `Runs at ${runs.map(clock).join(', ')}` : `First run ${first}, last run ${last}`;
  const days = isAllDays(state.intervalDays) ? '' : ` · ${describeDays(state.intervalDays)}`;
  return `${list} — ${runs.length} run${runs.length === 1 ? '' : 's'} a day; nothing starts at ${end}${days}`;
}
