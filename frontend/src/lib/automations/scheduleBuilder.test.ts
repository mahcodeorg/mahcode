import { describe, expect, it } from 'vitest';
import type { Schedule } from '../../api/automationTypes';
import { cronToDays, daysToCron, describeDays } from './days';
import { buildSchedule, defaultBuilderState, type BuilderState } from './scheduleBuilder';
import { cronToBuilder, scheduleToBuilder } from './scheduleParse';
import { describeWindow, windowRunMinutes } from './windowSummary';
import { utcToZonedWall, zonedWallToUtc } from './zonedTime';

const NOW = new Date(Date.UTC(2026, 10, 13, 12, 0));
const TZ = 'Europe/Berlin';
const base = (over: Partial<BuilderState>): BuilderState => ({ ...defaultBuilderState(TZ, NOW), ...over });

function cronOf(state: BuilderState): string {
  const result = buildSchedule(state);
  if (!result.ok) throw new Error(result.error);
  if (result.schedule.type !== 'cron') throw new Error(`expected cron, got ${result.schedule.type}`);
  return result.schedule.expr;
}

function roundTrip(state: BuilderState): BuilderState {
  const result = buildSchedule(state);
  if (!result.ok) throw new Error(result.error);
  return scheduleToBuilder(result.schedule, TZ, NOW);
}

describe('days', () => {
  it('compresses runs of three or more into ranges', () => {
    expect(daysToCron([1, 2, 3, 4, 5])).toBe('1-5');
    expect(daysToCron([0, 6])).toBe('0,6');
    expect(daysToCron([1, 3, 5])).toBe('1,3,5');
    expect(daysToCron([0, 1, 2, 3, 4, 5, 6])).toBe('*');
    expect(daysToCron([1, 2])).toBe('1,2');
  });

  it('parses numeric fields and rejects names', () => {
    expect(cronToDays('1-5')).toEqual([1, 2, 3, 4, 5]);
    expect(cronToDays('0,6')).toEqual([0, 6]);
    expect(cronToDays('7')).toEqual([0]);
    expect(cronToDays('MON')).toBeNull();
    expect(cronToDays('*/2')).toBeNull();
  });

  it('describes presets', () => {
    expect(describeDays([1, 2, 3, 4, 5])).toBe('Weekdays');
    expect(describeDays([6, 0])).toBe('Weekends');
    expect(describeDays([5, 1, 3])).toBe('Mon, Wed, Fri');
  });
});

describe('buildSchedule: interval', () => {
  it('uses an interval schedule when unrestricted', () => {
    const result = buildSchedule(base({ mode: 'interval', every: 45, unit: 'minutes' }));
    expect(result).toEqual({ ok: true, schedule: { type: 'interval', every_seconds: 2700 } });
  });

  it('every 30 min 09–17 Mon–Fri is */30 9-16 * * 1-5 (end hour exclusive)', () => {
    const state = base({ mode: 'interval', every: 30, unit: 'minutes', windowEnabled: true, windowStart: 9, windowEnd: 17, intervalDays: [1, 2, 3, 4, 5] });
    expect(cronOf(state)).toBe('*/30 9-16 * * 1-5');
    const runs = windowRunMinutes(state);
    expect(runs[0]).toBe(9 * 60);
    expect(runs[runs.length - 1]).toBe(16 * 60 + 30);
    expect(describeWindow(state)).toBe('First run 09:00, last run 16:30 — 16 runs a day; nothing starts at 17:00 · Weekdays');
  });

  it('hour steps inside a window', () => {
    const state = base({ mode: 'interval', every: 2, unit: 'hours', windowEnabled: true, windowStart: 9, windowEnd: 17 });
    expect(cronOf(state)).toBe('0 9-16/2 * * *');
    expect(describeWindow(state)).toBe('Runs at 09:00, 11:00, 13:00, 15:00 — 4 runs a day; nothing starts at 17:00');
    expect(cronOf({ ...state, every: 1 })).toBe('0 9-16 * * *');
    expect(cronOf({ ...state, windowEnd: 24, windowStart: 0, every: 6 })).toBe('0 0-23/6 * * *');
  });

  it('day restriction without a window becomes cron', () => {
    expect(cronOf(base({ mode: 'interval', every: 15, unit: 'minutes', intervalDays: [0, 6] }))).toBe('*/15 * * * 0,6');
    expect(cronOf(base({ mode: 'interval', every: 4, unit: 'hours', intervalDays: [1, 2, 3, 4, 5] }))).toBe('0 */4 * * 1-5');
  });

  it('validates', () => {
    expect(buildSchedule(base({ mode: 'interval', every: 4, unit: 'minutes' }))).toEqual({ ok: false, error: 'The shortest interval is 5 minutes' });
    expect(buildSchedule(base({ mode: 'interval', every: 45, unit: 'minutes', windowEnabled: true })).ok).toBe(false);
    expect(buildSchedule(base({ mode: 'interval', every: 5, unit: 'hours', intervalDays: [1] })).ok).toBe(false);
    expect(buildSchedule(base({ mode: 'interval', windowEnabled: true, windowStart: 17, windowEnd: 9 })).ok).toBe(false);
    expect(buildSchedule(base({ mode: 'interval', intervalDays: [] })).ok).toBe(false);
  });
});

describe('buildSchedule: calendar modes', () => {
  it('daily with several times and days', () => {
    expect(cronOf(base({ mode: 'daily', times: ['17:00', '09:00'], days: [1, 2, 3, 4, 5] }))).toBe('0 9,17 * * 1-5');
    expect(cronOf(base({ mode: 'daily', times: ['08:30'], days: [0, 1, 2, 3, 4, 5, 6] }))).toBe('30 8 * * *');
  });

  it('daily times must share minutes', () => {
    const result = buildSchedule(base({ mode: 'daily', times: ['09:00', '17:30'] }));
    expect(result.ok).toBe(false);
  });

  it('weekly and monthly', () => {
    expect(cronOf(base({ mode: 'weekly', weekday: 5, time: '16:45' }))).toBe('45 16 * * 5');
    expect(cronOf(base({ mode: 'monthly', monthDay: 15, time: '07:05' }))).toBe('5 7 15 * *');
    expect(buildSchedule(base({ mode: 'monthly', monthDay: 32 })).ok).toBe(false);
  });

  it('carries the time zone and inclusive active dates', () => {
    const result = buildSchedule(base({ mode: 'weekly', weekday: 1, time: '09:00', activeFrom: '2026-12-01', activeUntil: '2026-12-31' }));
    expect(result).toEqual({
      ok: true,
      schedule: {
        type: 'cron',
        expr: '0 9 * * 1',
        timezone: TZ,
        active_from: '2026-11-30T23:00:00.000Z',
        active_until: '2026-12-31T23:00:00.000Z',
      },
    });
  });

  it('once converts the wall time in the chosen zone', () => {
    const result = buildSchedule(base({ mode: 'once', onceAt: '2026-07-01T09:00' }));
    expect(result).toEqual({ ok: true, schedule: { type: 'once', at: '2026-07-01T07:00:00.000Z' } });
    expect(buildSchedule(base({ mode: 'once', onceAt: '' })).ok).toBe(false);
  });

  it('custom cron needs five fields; unknown zones are rejected', () => {
    expect(cronOf(base({ mode: 'cron', cronExpr: '  0  9  1-7 * 1 ' }))).toBe('0 9 1-7 * 1');
    expect(buildSchedule(base({ mode: 'cron', cronExpr: '0 9 * *' })).ok).toBe(false);
    expect(buildSchedule(base({ timezone: 'Mars/Olympus' })).ok).toBe(false);
  });
});

describe('round trip: builder -> cron -> builder', () => {
  const cases: [string, Partial<BuilderState>][] = [
    ['interval window', { mode: 'interval', every: 30, unit: 'minutes', windowEnabled: true, windowStart: 9, windowEnd: 17, intervalDays: [1, 2, 3, 4, 5] }],
    ['interval hours window', { mode: 'interval', every: 3, unit: 'hours', windowEnabled: true, windowStart: 6, windowEnd: 22, intervalDays: [0, 1, 2, 3, 4, 5, 6] }],
    ['interval hourly window', { mode: 'interval', every: 1, unit: 'hours', windowEnabled: true, windowStart: 8, windowEnd: 20, intervalDays: [1, 2, 3, 4, 5] }],
    ['interval days only', { mode: 'interval', every: 15, unit: 'minutes', windowEnabled: false, intervalDays: [0, 6] }],
    ['interval hours days only', { mode: 'interval', every: 2, unit: 'hours', windowEnabled: false, intervalDays: [1, 3, 5] }],
    ['interval plain', { mode: 'interval', every: 90, unit: 'minutes', windowEnabled: false }],
    ['daily', { mode: 'daily', times: ['09:00', '13:00', '17:00'], days: [1, 2, 3, 4, 5] }],
    ['daily every day', { mode: 'daily', times: ['07:30'], days: [0, 1, 2, 3, 4, 5, 6] }],
    ['weekly', { mode: 'weekly', weekday: 0, time: '18:15' }],
    ['monthly', { mode: 'monthly', monthDay: 31, time: '23:59' }],
    ['once', { mode: 'once', onceAt: '2027-01-02T03:04' }],
    ['dates', { mode: 'daily', times: ['09:00'], days: [1, 2], activeFrom: '2026-12-01', activeUntil: '2027-01-31' }],
  ];

  it.each(cases)('%s', (_name, over) => {
    const state = base(over);
    const back = roundTrip(state);
    expect(back.mode).toBe(state.mode);
    expect(buildSchedule(back)).toEqual(buildSchedule(state));
    for (const key of Object.keys(over) as (keyof BuilderState)[]) {
      if (key === 'every' && state.unit === 'minutes' && state.every % 60 === 0) continue;
      expect(back[key]).toEqual(state[key]);
    }
  });

  it('90 minutes stays minutes; 120 minutes reads back as 2 hours', () => {
    expect(roundTrip(base({ mode: 'interval', every: 120, unit: 'minutes' }))).toMatchObject({ every: 2, unit: 'hours' });
  });

  it('opens unknown cron in Custom mode with the expression kept', () => {
    for (const expr of ['*/15 * * * *', '0 9 * 1 *', '0 9 1 * 1', '0 9 * * MON', '*/7 9-16 * * *', '0 0 L * *', '0 9-17/2,20 * * *']) {
      const state = scheduleToBuilder({ type: 'cron', expr, timezone: 'UTC' }, TZ, NOW);
      expect(state.mode, expr).toBe('cron');
      expect(state.cronExpr).toBe(expr);
      expect(state.timezone).toBe('UTC');
    }
  });

  it('reads the single-time single-day form as weekly', () => {
    expect(cronToBuilder('0 9 * * 1')).toEqual({ mode: 'weekly', weekday: 1, time: '09:00' });
  });

  it('preserves an interval start_at', () => {
    const schedule: Schedule = { type: 'interval', every_seconds: 3600, start_at: '2026-11-14T08:00:00Z' };
    const state = scheduleToBuilder(schedule, TZ, NOW);
    expect(buildSchedule(state)).toEqual({ ok: true, schedule });
  });
});

describe('zoned time', () => {
  it('converts across DST', () => {
    expect(zonedWallToUtc('2026-03-29T03:30', TZ)?.toISOString()).toBe('2026-03-29T01:30:00.000Z');
    expect(zonedWallToUtc('2026-01-15T09:00', 'America/New_York')?.toISOString()).toBe('2026-01-15T14:00:00.000Z');
    expect(utcToZonedWall('2026-07-01T07:00:00Z', TZ)).toBe('2026-07-01T09:00');
    expect(zonedWallToUtc('nope', TZ)).toBeNull();
  });
});
