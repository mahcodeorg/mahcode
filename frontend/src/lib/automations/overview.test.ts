import { describe, expect, it } from 'vitest';
import { automation, run } from './fixtures.testutil';
import { automationPhase, automationStats, groupAutomations, introExpanded, isCompletedOnce, lastRunText, scheduleStatusText, statChips } from './overview';

const NOW = Date.parse('2026-11-14T08:00:00Z');
const once = (over = {}) =>
  automation({
    id: 'once',
    name: 'Say hello',
    schedule: { type: 'once', at: '2026-11-13T19:14:00Z' },
    enabled: false,
    next_run_at: null,
    last_run: run({ started_at: '2026-11-13T19:14:00Z', finished_at: '2026-11-13T19:15:00Z' }),
    ...over,
  });

describe('automation phase', () => {
  it('treats a finished one-time run as completed, not paused', () => {
    expect(isCompletedOnce(once())).toBe(true);
    expect(automationPhase(once())).toBe('completed');
    expect(automationPhase(once({ last_run: null }))).toBe('paused');
    expect(automationPhase(automation({ enabled: false }))).toBe('paused');
    expect(automationPhase(automation())).toBe('active');
  });
});

describe('automationStats', () => {
  const list = [
    automation({ id: 'a', next_run_at: '2026-11-14T10:00:00Z' }),
    automation({ id: 'b', next_run_at: '2026-11-14T08:25:00Z', last_run: run({ status: 'failed', finished_at: '2026-11-14T06:00:00Z' }) }),
    automation({ id: 'c', enabled: false, next_run_at: '2026-11-14T08:01:00Z', last_run: run({ status: 'failed', finished_at: '2026-11-12T06:00:00Z' }) }),
    once(),
  ];

  it('counts phases, the soonest enabled run and recent failures', () => {
    expect(automationStats(list, NOW)).toEqual({ active: 2, paused: 1, completed: 1, nextRunAt: '2026-11-14T08:25:00Z', failedRecently: 1 });
  });

  it('builds chips and omits empty optional ones', () => {
    const chips = statChips(automationStats(list, NOW), NOW);
    expect(chips.map((c) => c.key)).toEqual(['active', 'paused', 'completed', 'next', 'failed']);
    expect(chips.find((c) => c.key === 'next')!.value).toBe('in 25 min');
    expect(chips.find((c) => c.key === 'failed')!.tone).toBe('danger');
    const quiet = statChips(automationStats([automation({ enabled: false })], NOW), NOW);
    expect(quiet.map((c) => c.key)).toEqual(['active', 'paused', 'failed']);
    expect(quiet.at(-1)!.tone).toBe('default');
  });
});

describe('row text', () => {
  it('describes the next run, pause and completion', () => {
    expect(scheduleStatusText(automation({ next_run_at: '2026-11-14T08:25:00Z' }), NOW, 'UTC')).toBe('Next run: in 25 min (Today 08:25)');
    expect(scheduleStatusText(automation({ enabled: false }), NOW)).toBe('Paused · turn on to resume');
    expect(scheduleStatusText(automation({ next_run_at: null }), NOW)).toBe('No upcoming runs');
    expect(scheduleStatusText(once(), NOW, 'UTC')).toBe('Completed · ran Fri, Nov 13, 19:14');
  });

  it('summarizes the last run', () => {
    expect(lastRunText(automation(), NOW)).toBeNull();
    expect(lastRunText(automation({ last_run: run({ started_at: '2026-11-14T06:00:00Z' }) }), NOW)).toBe('Last run 2h ago · Succeeded');
    expect(lastRunText(automation({ last_run: run({ status: 'running', started_at: '2026-11-14T07:55:00Z' }) }), NOW)).toBe('Running · started 5m ago');
  });
});

describe('groupAutomations', () => {
  it('orders active, paused, completed and drops empty groups', () => {
    const groups = groupAutomations([once(), automation({ id: 'p', enabled: false }), automation({ id: 'x' })]);
    expect(groups.map((g) => [g.title, g.items.map((a) => a.id)])).toEqual([
      ['Active', ['x']],
      ['Paused', ['p']],
      ['Completed', ['once']],
    ]);
    expect(groupAutomations([automation()]).map((g) => g.phase)).toEqual(['active']);
  });
});

describe('introExpanded', () => {
  it('is always open when empty, collapsed by default otherwise', () => {
    expect(introExpanded(0, null)).toBe(true);
    expect(introExpanded(0, false)).toBe(true);
    expect(introExpanded(3, null)).toBe(false);
    expect(introExpanded(3, true)).toBe(true);
  });
});
