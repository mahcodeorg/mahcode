// Wire `Schedule` -> builder state. Cron expressions the builder can produce
// map back to their mode; anything else opens in Custom cron mode.

import type { Schedule } from '../../api/automationTypes';
import { ALL_DAYS, cronToDays, isAllDays } from './days';
import { defaultBuilderState, formatTime, type BuilderState, type IntervalUnit } from './scheduleBuilder';
import { utcToZonedWall } from './zonedTime';

const NUM = /^\d{1,2}$/;

function num(field: string, min: number, max: number): number | null {
  if (!NUM.test(field)) return null;
  const n = Number(field);
  return n >= min && n <= max ? n : null;
}

/** `a`, `a-b` or `a-b/n` hour field → window [start, end) and step. */
function hourWindow(field: string): { start: number; end: number; step: number } | null {
  const match = /^(\d{1,2})(?:-(\d{1,2}))?(?:\/(\d{1,2}))?$/.exec(field);
  if (!match) return null;
  const start = Number(match[1]);
  const last = match[2] === undefined ? start : Number(match[2]);
  const step = match[3] === undefined ? 1 : Number(match[3]);
  if (start > 23 || last > 23 || last < start || step < 1 || step > 23) return null;
  if (match[2] === undefined && match[3] !== undefined) return null;
  return { start, end: last + 1, step };
}

/** Builder fields for a cron expression, or null when it needs Custom mode. */
export function cronToBuilder(expr: string): Partial<BuilderState> | null {
  const fields = expr.trim().split(/\s+/);
  if (fields.length !== 5) return null;
  const [m, h, dom, mon, dow] = fields as [string, string, string, string, string];
  if (mon !== '*') return null;
  const days = cronToDays(dow);

  // Interval in minutes: */N with an optional hour window.
  const minuteStep = /^\*\/(\d{1,2})$/.exec(m);
  if (minuteStep && dom === '*' && days) {
    const every = Number(minuteStep[1]);
    if (every < 5 || every >= 60 || 60 % every !== 0) return null;
    if (h === '*') {
      // Unrestricted `*/N * * * *` is a wall-clock-aligned cron; keep it custom.
      if (isAllDays(days)) return null;
      return { mode: 'interval', every, unit: 'minutes', windowEnabled: false, intervalDays: days };
    }
    const window = hourWindow(h);
    if (!window || window.step !== 1) return null;
    return { mode: 'interval', every, unit: 'minutes', windowEnabled: true, windowStart: window.start, windowEnd: window.end, intervalDays: days };
  }

  const minute = num(m, 0, 59);
  if (minute === null || !days) return null;

  // Interval in hours: `0 */N`, `0 *`, `0 a-b`, `0 a-b/N`.
  if (minute === 0 && dom === '*') {
    const anyStep = /^\*(?:\/(\d{1,2}))?$/.exec(h);
    if (anyStep) {
      const every = anyStep[1] === undefined ? 1 : Number(anyStep[1]);
      if (every < 1 || every > 23 || 24 % every !== 0 || isAllDays(days)) return null;
      return { mode: 'interval', every, unit: 'hours', windowEnabled: false, intervalDays: days };
    }
    if (h.includes('-')) {
      const window = hourWindow(h);
      if (!window) return null;
      return { mode: 'interval', every: window.step, unit: 'hours', windowEnabled: true, windowStart: window.start, windowEnd: window.end, intervalDays: days };
    }
  }

  const hours = h.split(',').map((part) => num(part, 0, 23));
  if (hours.some((hour) => hour === null)) return null;
  const sortedHours = [...new Set(hours as number[])].sort((a, b) => a - b);

  if (dom !== '*') {
    const monthDay = num(dom, 1, 31);
    if (monthDay === null || dow !== '*' || sortedHours.length !== 1) return null;
    return { mode: 'monthly', monthDay, time: formatTime(sortedHours[0]!, minute) };
  }
  if (sortedHours.length === 1 && days.length === 1) {
    return { mode: 'weekly', weekday: days[0]!, time: formatTime(sortedHours[0]!, minute) };
  }
  return { mode: 'daily', times: sortedHours.map((hour) => formatTime(hour, minute)), days };
}

function dateIn(iso: string | null | undefined, timeZone: string, endExclusive: boolean): string {
  if (!iso) return '';
  const time = Date.parse(iso);
  if (Number.isNaN(time)) return '';
  // An exclusive end at midnight shows as the (inclusive) previous day.
  return utcToZonedWall(new Date(endExclusive ? time - 60_000 : time), timeZone).slice(0, 10);
}

/** Builder state for an existing schedule; `fallbackTz` covers zone-less kinds. */
export function scheduleToBuilder(schedule: Schedule, fallbackTz: string, now = new Date()): BuilderState {
  const base = defaultBuilderState(fallbackTz, now);
  if (schedule.type === 'once') {
    return { ...base, mode: 'once', onceAt: utcToZonedWall(schedule.at, fallbackTz) || base.onceAt };
  }
  const timezone = schedule.type === 'cron' && schedule.timezone ? schedule.timezone : fallbackTz;
  const bounds = {
    activeFrom: dateIn(schedule.active_from, timezone, false),
    activeUntil: dateIn(schedule.active_until, timezone, true),
  };
  if (schedule.type === 'interval') {
    const seconds = schedule.every_seconds;
    const isDays = seconds % 86_400 === 0;
    const isHours = !isDays && seconds % 3600 === 0;
    const unit: IntervalUnit = isDays ? 'days' : isHours ? 'hours' : 'minutes';
    const every = isDays ? seconds / 86_400 : isHours ? seconds / 3600 : Math.round(seconds / 60);
    return {
      ...base,
      ...bounds,
      timezone,
      mode: 'interval',
      every,
      unit,
      windowEnabled: false,
      intervalDays: [...ALL_DAYS],
      startAt: schedule.start_at ?? null,
    };
  }
  const parsed = cronToBuilder(schedule.expr);
  return { ...base, ...bounds, timezone, cronExpr: schedule.expr, ...(parsed ?? { mode: 'cron' }) };
}
