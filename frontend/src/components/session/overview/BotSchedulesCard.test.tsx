import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { Automation } from '../../../api/automationTypes';
import type { ApiClient } from '../../../api/http';
import { buildSchedule } from '../../../lib/automations/scheduleBuilder';
import { scheduleToBuilder } from '../../../lib/automations/scheduleParse';
import { BotScheduleForm } from './BotScheduleModal';
import { BotSchedulesCard, formatScheduleDetail } from './BotSchedulesCard';

const dummyApi = {
  previewSchedule: async () => ({ valid: true, error: null, description: 'ok', next_runs: [] }),
} as unknown as ApiClient;

const multiDaySchedule: Automation = {
  id: 'auto-3d',
  name: 'Release audit',
  project_id: 'p1',
  project_name: 'mahcode',
  prompt: 'Check every open PR and summarize release blockers in full detail.',
  schedule: {
    type: 'interval',
    every_seconds: 259_200,
    start_at: '2026-12-26T05:00:00+02:00',
  },
  schedule_description: 'Every 3 days, starting 2026-12-26T05:00:00+02:00',
  enabled: true,
  model: null,
  agent: null,
  session_ttl_seconds: null,
  overlap: 'skip',
  catch_up: 'skip',
  next_run_at: '2026-12-26T03:00:00Z',
  last_run: {
    id: 'run-1',
    automation_id: 'auto-3d',
    session_id: 'sess-1',
    trigger: 'schedule',
    scheduled_for: '2026-12-23T03:00:00Z',
    started_at: '2026-12-23T03:00:00Z',
    finished_at: '2026-12-23T03:00:12Z',
    status: 'succeeded',
    error: null,
  },
  target_bot_id: 'bot-1',
  created_at: '2026-12-20T00:00:00Z',
  updated_at: '2026-12-20T00:00:00Z',
};

const cronSchedule: Automation = {
  ...multiDaySchedule,
  id: 'auto-cron',
  name: 'Weekday digest',
  prompt: 'Post a concise weekday engineering digest.',
  schedule: { type: 'cron', expr: '0 9 * * 1-5', timezone: 'Europe/Athens' },
  schedule_description: 'At 09:00, Monday through Friday',
  enabled: false,
  last_run: {
    ...multiDaySchedule.last_run!,
    id: 'run-2',
    automation_id: 'auto-cron',
    status: 'failed',
  },
};

describe('formatScheduleDetail', () => {
  it('formats cron, interval with human start date, interval without anchor, and once schedules', () => {
    expect(formatScheduleDetail(cronSchedule.schedule)).toBe('0 9 * * 1-5 · Europe/Athens');
    const multiDayDetail = formatScheduleDetail(multiDaySchedule.schedule);
    expect(multiDayDetail).toContain('every 3d · starts ');
    expect(multiDayDetail).not.toContain('2026-12-26T05:00:00+02:00');
    expect(formatScheduleDetail({ type: 'interval', every_seconds: 7200 })).toBe('every 2h');
    expect(formatScheduleDetail({ type: 'interval', every_seconds: 900 })).toBe('every 15m');
    expect(formatScheduleDetail({ type: 'once', at: '2026-12-30T10:00:00Z' })).toContain('at ');
  });
});

describe('BotSchedulesCard', () => {
  it('renders a compact single-row badge with emerald styling when count > 0 and no inline schedule cards', () => {
    const html = renderToStaticMarkup(
      <BotSchedulesCard
        api={dummyApi}
        botId="bot-1"
        initialSchedules={[multiDaySchedule, cronSchedule]}
      />,
    );

    expect(html).toContain('Schedules');
    expect(html).toContain('bg-emerald-500/15');
    expect(html).toContain('>2<');
    expect(html).toContain('>Add<');
    expect(html).toContain('title="Manage schedules in Bot settings"');

    // Verbose inline details must not appear in BotOverview
    expect(html).not.toContain('Release audit');
    expect(html).not.toContain('Weekday digest');
    expect(html).not.toContain('2026-12-26T05:00:00+02:00');
    expect(html).not.toContain('Check every open PR');
  });

  it('renders a muted count badge when there are no schedules', () => {
    const html = renderToStaticMarkup(
      <BotSchedulesCard
        api={dummyApi}
        botId="bot-1"
        initialSchedules={[]}
      />,
    );

    expect(html).toContain('Schedules');
    expect(html).toContain('bg-fg/10');
    expect(html).not.toContain('bg-emerald-500/15');
    expect(html).toContain('>0<');
    expect(html).toContain('>Add<');
  });
});

describe('BotScheduleForm', () => {
  it('renders create mode with empty fields and Create schedule action', () => {
    const html = renderToStaticMarkup(
      <BotScheduleForm
        api={dummyApi}
        botId="bot-1"
        projectId="p1"
        editing={null}
        onSaved={() => undefined}
        onClose={() => undefined}
      />,
    );

    expect(html).toContain('New schedule');
    expect(html).toContain('Create schedule');
    expect(html).toContain('id="bot-sched-name"');
    expect(html).toContain('id="bot-sched-prompt"');
    expect(html).toContain('rows="6"');
    expect(html).toContain('aria-label="Schedule type"');
    expect(html).not.toContain('Clear anchor');
  });

  it('renders edit mode pre-populated with name, schedule, anchor, and full prompt', () => {
    const html = renderToStaticMarkup(
      <BotScheduleForm
        api={dummyApi}
        botId="bot-1"
        projectId="p1"
        editing={multiDaySchedule}
        onSaved={() => undefined}
        onClose={() => undefined}
      />,
    );

    expect(html).toContain('Edit schedule');
    expect(html).toContain('Save changes');
    expect(html).toContain('value="Release audit"');
    expect(html).toContain('Check every open PR and summarize release blockers in full detail.');
    expect(html).toContain('Anchor:');
    expect(html).toContain('2026-12-26T05:00:00+02:00');
    expect(html).toContain('Clear anchor');
    expect(html).toContain('<option value="days" selected="">days</option>');
    expect(html).toContain('value="3"');
  });
});

describe('multi-day interval with anchor round-trip', () => {
  it('decodes every_seconds: 259200 as 3 days and preserves start_at anchor', () => {
    const state = scheduleToBuilder(multiDaySchedule.schedule, 'Europe/Athens');
    expect(state.mode).toBe('interval');
    expect(state.every).toBe(3);
    expect(state.unit).toBe('days');
    expect(state.startAt).toBe('2026-12-26T05:00:00+02:00');

    const rebuilt = buildSchedule(state);
    expect(rebuilt).toEqual({
      ok: true,
      schedule: {
        type: 'interval',
        every_seconds: 259_200,
        start_at: '2026-12-26T05:00:00+02:00',
      },
    });
  });
});
