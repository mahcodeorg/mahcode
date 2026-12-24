// @vitest-environment happy-dom
import { act, useState } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Automation } from '../../../api/automationTypes';
import type { ApiClient } from '../../../api/http';
import { BotSchedulesTab, formatScheduleDescription, formatScheduleDetail } from './BotSchedulesTab';

const dummyApi = {
  listAutomations: async () => [],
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

describe('formatScheduleDetail / formatScheduleDescription', () => {
  it('formats cron, interval with human start date, interval without anchor, and once schedules', () => {
    expect(formatScheduleDetail(cronSchedule.schedule)).toBe('0 9 * * 1-5 · Europe/Athens');
    const multiDayDetail = formatScheduleDetail(multiDaySchedule.schedule);
    expect(multiDayDetail).toContain('every 3d · starts ');
    expect(multiDayDetail).not.toContain('2026-12-26T05:00:00+02:00');
    expect(formatScheduleDetail({ type: 'interval', every_seconds: 7200 })).toBe('every 2h');
    expect(formatScheduleDetail({ type: 'interval', every_seconds: 900 })).toBe('every 15m');
    expect(formatScheduleDetail({ type: 'once', at: '2026-12-30T10:00:00Z' })).toContain('at ');
  });

  it('replaces raw ISO timestamps inside schedule descriptions', () => {
    const formatted = formatScheduleDescription('Every 3 days, starting 2026-12-26T05:00:00+02:00');
    expect(formatted).toContain('Every 3 days, starting ');
    expect(formatted).not.toContain('2026-12-26T05:00:00+02:00');
  });
});

describe('BotSchedulesTab', () => {
  it('renders clean empty state when there are no schedules', () => {
    const html = renderToStaticMarkup(
      <BotSchedulesTab
        api={dummyApi}
        botId="bot-1"
        projectId="p1"
        initialSchedules={[]}
      />,
    );

    expect(html).toContain('No schedules yet');
    expect(html).toContain('Add schedule');
    expect(html).not.toContain('aria-label="Schedule list"');
  });

  it('renders schedule cards with formatted dates, toggle/edit/run/delete controls, and prompt preview', () => {
    const html = renderToStaticMarkup(
      <BotSchedulesTab
        api={dummyApi}
        botId="bot-1"
        projectId="p1"
        initialSchedules={[multiDaySchedule, cronSchedule]}
      />,
    );

    expect(html).toContain('Release audit');
    expect(html).toContain('role="switch"');
    expect(html).toContain('aria-label="Toggle Release audit"');
    expect(html).toContain('aria-label="Edit Release audit"');
    expect(html).toContain('aria-label="Run Release audit now"');
    expect(html).toContain('aria-label="Delete Release audit"');
    expect(html).toContain('every 3d · starts ');
    expect(html).not.toContain('2026-12-26T05:00:00+02:00');
    expect(html).toContain('Next: ');
    expect(html).toContain('last succeeded');
    expect(html).toContain('Check every open PR and summarize release blockers in full detail.');

    expect(html).toContain('Weekday digest');
    expect(html).toContain('aria-label="Edit Weekday digest"');
    expect(html).toContain('0 9 * * 1-5 · Europe/Athens');
    expect(html).toContain('last failed');
    expect(html).toContain('Post a concise weekday engineering digest.');
    expect(html).toContain('line-clamp-3');
    expect(html).toContain('title="Click to view and edit full prompt"');
  });

  describe('fetch stability on re-render', () => {
    let container: HTMLDivElement;
    let root: Root;

    beforeEach(() => {
      (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
      container = document.createElement('div');
      document.body.appendChild(container);
      root = createRoot(container);
    });

    afterEach(() => {
      act(() => root.unmount());
      container.remove();
    });

    it('fetches once on mount even when parent re-renders with a new inline onSchedulesChanged callback', async () => {
      const listAutomations = vi.fn(async () => [multiDaySchedule]);
      const testApi = {
        listAutomations,
        previewSchedule: async () => ({ valid: true, error: null, description: 'ok', next_runs: [] }),
      } as unknown as ApiClient;

      let triggerParentRender!: () => void;
      const onSchedulesChangedSpy = vi.fn();

      function ParentHarness() {
        const [, setRefreshKey] = useState(0);
        triggerParentRender = () => setRefreshKey((k) => k + 1);
        return (
          <BotSchedulesTab
            api={testApi}
            botId="bot-1"
            projectId="p1"
            onSchedulesChanged={(count) => {
              onSchedulesChangedSpy(count);
              setRefreshKey((k) => k + 1);
            }}
          />
        );
      }

      await act(async () => {
        root.render(<ParentHarness />);
      });

      expect(listAutomations).toHaveBeenCalledTimes(1);
      expect(onSchedulesChangedSpy).not.toHaveBeenCalled();

      await act(async () => {
        triggerParentRender();
      });
      await act(async () => {
        triggerParentRender();
      });

      expect(listAutomations).toHaveBeenCalledTimes(1);
      expect(container.textContent).toContain('Release audit');
    });

    it('drops a schedule removed on the daemon when the refresh key changes', async () => {
      let list = [multiDaySchedule, cronSchedule];
      const testApi = { listAutomations: async () => list } as unknown as ApiClient;
      const changed = vi.fn();
      const render = (refreshKey: number) =>
        root.render(
          <BotSchedulesTab api={testApi} botId="bot-1" projectId="p1" refreshKey={refreshKey} onSchedulesChanged={changed} />,
        );

      await act(async () => render(0));
      expect(container.textContent).toContain('Release audit');

      list = [cronSchedule];
      await act(async () => render(1));
      expect(container.textContent).not.toContain('Release audit');
      expect(container.textContent).toContain('Weekday digest');
      // The host is not notified, which would bump the key again.
      expect(changed).not.toHaveBeenCalled();
    });
  });
});
