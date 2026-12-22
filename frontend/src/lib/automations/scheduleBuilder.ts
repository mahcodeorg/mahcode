// Schedule builder state (what the editor shows) -> wire `Schedule`.
//
// Modes: Interval, Daily, Weekly, Monthly, Once, Custom cron. Interval
// without restrictions maps to `{type:"interval"}`; with an active-hours
// window or a day restriction it becomes a cron expression.
//
// Active-hours window semantics: start inclusive, end exclusive, whole hours.
// "Every 30 min, 09:00–17:00, Mon–Fri" => `*/30 9-16 * * 1-5`: the last run
// starts at 16:30 and nothing starts at 17:00.

import type { Schedule } from '../../api/automationTypes';
import { daysToCron, isAllDays, normalizeDays } from './days';
import { isValidTimeZone, zonedWallToUtc } from './zonedTime';

export type ScheduleMode = 'interval' | 'daily' | 'weekly' | 'monthly' | 'once' | 'cron';
export type IntervalUnit = 'minutes' | 'hours' | 'days';

export const SCHEDULE_MODES: { id: ScheduleMode; label: string }[] = [
  { id: 'interval', label: 'Interval' },
  { id: 'daily', label: 'Daily' },
  { id: 'weekly', label: 'Weekly' },
  { id: 'monthly', label: 'Monthly' },
  { id: 'once', label: 'Once' },
  { id: 'cron', label: 'Custom cron' },
];

export interface BuilderState {
  mode: ScheduleMode;
  timezone: string;
  // Interval
  every: number;
  unit: IntervalUnit;
  windowEnabled: boolean;
  /** First hour of the active window, 0–23 (inclusive). */
  windowStart: number;
  /** End of the active window, 1–24 (exclusive). */
  windowEnd: number;
  intervalDays: number[];
  /** Preserved `start_at` of an interval schedule loaded from the daemon. */
  startAt: string | null;
  // Daily
  times: string[];
  days: number[];
  // Weekly / Monthly
  weekday: number;
  monthDay: number;
  /** `HH:MM` for weekly and monthly. */
  time: string;
  // Once: wall time `YYYY-MM-DDTHH:MM` in `timezone`
  onceAt: string;
  // Custom
  cronExpr: string;
  /** Optional `YYYY-MM-DD` bounds (inclusive) for repeating schedules. */
  activeFrom: string;
  activeUntil: string;
}

export const MIN_INTERVAL_SECONDS = 300;
export const MAX_INTERVAL_SECONDS = 30 * 86_400;
/** Minute steps cron can repeat evenly every hour. */
export const CRON_MINUTE_STEPS = [5, 6, 10, 12, 15, 20, 30];

const pad = (n: number) => n.toString().padStart(2, '0');
const TIME = /^([01]\d|2[0-3]):([0-5]\d)$/;

export function parseTime(value: string): { hour: number; minute: number } | null {
  const match = TIME.exec(value.trim());
  return match ? { hour: Number(match[1]), minute: Number(match[2]) } : null;
}

export function formatTime(hour: number, minute: number): string {
  return `${pad(hour)}:${pad(minute)}`;
}

export function defaultBuilderState(timezone: string, now = new Date()): BuilderState {
  const tomorrow = new Date(now.getTime() + 86_400_000);
  const date = `${tomorrow.getFullYear()}-${pad(tomorrow.getMonth() + 1)}-${pad(tomorrow.getDate())}`;
  return {
    mode: 'daily',
    timezone,
    every: 30,
    unit: 'minutes',
    windowEnabled: false,
    windowStart: 9,
    windowEnd: 17,
    intervalDays: [0, 1, 2, 3, 4, 5, 6],
    startAt: null,
    times: ['09:00'],
    days: [1, 2, 3, 4, 5],
    weekday: 1,
    monthDay: 1,
    time: '09:00',
    onceAt: `${date}T09:00`,
    cronExpr: '0 9 * * 1-5',
    activeFrom: '',
    activeUntil: '',
  };
}

export type BuildResult = { ok: true; schedule: Schedule } | { ok: false; error: string };

const fail = (error: string): BuildResult => ({ ok: false, error });

/** Interval length in seconds (minutes that are whole hours count as hours). */
export function intervalSeconds(state: Pick<BuilderState, 'every' | 'unit'>): number {
  const factor = state.unit === 'days' ? 86_400 : state.unit === 'hours' ? 3600 : 60;
  return Math.round(state.every) * factor;
}

function intervalCron(state: BuilderState): BuildResult | string {
  const seconds = intervalSeconds(state);
  const minutes = seconds / 60;
  const dow = daysToCron(state.intervalDays);
  let hours = '*';
  if (state.windowEnabled) {
    const { windowStart: start, windowEnd: end } = state;
    if (!(start >= 0 && start <= 23 && end >= 1 && end <= 24 && end > start)) {
      return fail('Active hours must end after they start (same day)');
    }
    hours = end - 1 === start ? String(start) : `${start}-${end - 1}`;
  }
  if (minutes < 60) {
    if (!CRON_MINUTE_STEPS.includes(minutes)) {
      return fail('With active hours or days, use 5, 6, 10, 12, 15, 20 or 30 minutes, or whole hours');
    }
    return `*/${minutes} ${hours} * * ${dow}`;
  }
  if (minutes % 60 !== 0) return fail('With active hours or days, use minutes that divide an hour, or whole hours');
  const step = minutes / 60;
  if (step > 23) return fail('With active hours or days, the interval must be under 24 hours');
  if (!state.windowEnabled) {
    if (24 % step !== 0) return fail('Without active hours, use an hour step that divides 24 (1, 2, 3, 4, 6, 8, 12)');
    return `0 ${step === 1 ? '*' : `*/${step}`} * * ${dow}`;
  }
  // A one-hour window has a single run at its start; the step is moot.
  return `0 ${step === 1 || !hours.includes('-') ? hours : `${hours}/${step}`} * * ${dow}`;
}

function windowBounds(state: BuilderState): { ok: true; from?: string; until?: string } | { ok: false; error: string } {
  let from: string | undefined;
  let until: string | undefined;
  if (state.activeFrom) {
    const date = zonedWallToUtc(state.activeFrom, state.timezone);
    if (!date) return { ok: false, error: 'Invalid start date' };
    from = date.toISOString();
  }
  if (state.activeUntil) {
    const date = zonedWallToUtc(state.activeUntil, state.timezone);
    if (!date) return { ok: false, error: 'Invalid end date' };
    // Inclusive end date: active until the start of the following day.
    const next = zonedWallToUtc(nextDate(state.activeUntil), state.timezone);
    until = (next ?? date).toISOString();
  }
  if (from && until && until <= from) return { ok: false, error: 'The end date must be on or after the start date' };
  return { ok: true, from, until };
}

export function nextDate(date: string): string {
  const [y, m, d] = date.split('-').map(Number);
  const next = new Date(Date.UTC(y!, m! - 1, d! + 1));
  return `${next.getUTCFullYear()}-${pad(next.getUTCMonth() + 1)}-${pad(next.getUTCDate())}`;
}

/** Cron for the calendar modes (daily, weekly, monthly), or a validation error. */
function calendarCron(state: BuilderState): BuildResult | string {
  if (state.mode === 'daily') {
    const parsed = state.times.map(parseTime);
    if (parsed.length === 0) return fail('Add at least one time');
    if (parsed.some((t) => t === null)) return fail('Times must look like 09:00');
    const times = parsed as { hour: number; minute: number }[];
    const minute = times[0]!.minute;
    if (times.some((t) => t.minute !== minute)) return fail('All times must share the same minutes (e.g. 09:00 and 17:00)');
    if (normalizeDays(state.days).length === 0) return fail('Pick at least one day');
    const hours = [...new Set(times.map((t) => t.hour))].sort((a, b) => a - b).join(',');
    return `${minute} ${hours} * * ${daysToCron(state.days)}`;
  }
  const time = parseTime(state.time);
  if (!time) return fail('Time must look like 09:00');
  if (state.mode === 'weekly') {
    if (!(state.weekday >= 0 && state.weekday <= 6)) return fail('Pick a day of the week');
    return `${time.minute} ${time.hour} * * ${state.weekday}`;
  }
  if (!(Number.isInteger(state.monthDay) && state.monthDay >= 1 && state.monthDay <= 31)) return fail('Day of month must be 1–31');
  return `${time.minute} ${time.hour} ${state.monthDay} * *`;
}

/** Translates the builder into a wire schedule, or explains what is wrong. */
export function buildSchedule(state: BuilderState): BuildResult {
  if (!isValidTimeZone(state.timezone)) return fail('Unknown time zone');
  if (state.mode === 'once') {
    const at = zonedWallToUtc(state.onceAt, state.timezone);
    if (!at || !state.onceAt.includes('T')) return fail('Pick a date and time');
    return { ok: true, schedule: { type: 'once', at: at.toISOString() } };
  }
  const bounds = windowBounds(state);
  if (!bounds.ok) return fail(bounds.error);
  const extra = { ...(bounds.from ? { active_from: bounds.from } : {}), ...(bounds.until ? { active_until: bounds.until } : {}) };
  let expr: BuildResult | string;
  if (state.mode === 'interval') {
    if (!Number.isFinite(state.every) || state.every <= 0) return fail('Enter how often to run');
    const seconds = intervalSeconds(state);
    if (seconds < MIN_INTERVAL_SECONDS) return fail('The shortest interval is 5 minutes');
    if (seconds > MAX_INTERVAL_SECONDS) return fail('The longest interval is 30 days');
    if (normalizeDays(state.intervalDays).length === 0) return fail('Pick at least one day');
    if (!state.windowEnabled && isAllDays(state.intervalDays)) {
      return {
        ok: true,
        schedule: { type: 'interval', every_seconds: seconds, ...(state.startAt ? { start_at: state.startAt } : {}), ...extra },
      };
    }
    expr = intervalCron(state);
  } else if (state.mode === 'cron') {
    const fields = state.cronExpr.trim().split(/\s+/).filter(Boolean);
    if (fields.length !== 5) return fail('Cron needs 5 fields: minute hour day-of-month month day-of-week');
    expr = fields.join(' ');
  } else {
    expr = calendarCron(state);
  }
  if (typeof expr !== 'string') return expr;
  return { ok: true, schedule: { type: 'cron', expr, timezone: state.timezone, ...extra } };
}

/** Non-blocking notes about a valid schedule (e.g. months without day 31). */
export function scheduleWarnings(state: BuilderState): string[] {
  if (state.mode === 'monthly' && state.monthDay > 28) {
    return [`Months without day ${state.monthDay} are skipped.`];
  }
  return [];
}
