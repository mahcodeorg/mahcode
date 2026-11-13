// Test fixtures for automations.

import type { Automation, AutomationRun } from '../../api/automationTypes';

export function run(over: Partial<AutomationRun> = {}): AutomationRun {
  return {
    id: 'r1',
    automation_id: 'a1',
    session_id: 's1',
    trigger: 'schedule',
    scheduled_for: '2026-11-12T09:00:00Z',
    started_at: '2026-11-12T09:00:01Z',
    finished_at: '2026-11-12T09:02:30Z',
    status: 'succeeded',
    error: null,
    ...over,
  };
}

export function automation(over: Partial<Automation> = {}): Automation {
  return {
    id: 'a1',
    name: 'Morning triage',
    project_id: 'p1',
    project_name: 'mahcode',
    prompt: 'Summarize new issues',
    schedule: { type: 'cron', expr: '0 9 * * 1-5', timezone: 'Europe/Berlin' },
    schedule_description: 'At 09:00 on weekdays',
    enabled: true,
    model: null,
    agent: null,
    session_ttl_seconds: null,
    overlap: 'skip',
    catch_up: 'skip',
    next_run_at: '2026-11-13T08:00:00Z',
    last_run: null,
    created_at: '2026-11-01T00:00:00Z',
    updated_at: '2026-11-01T00:00:00Z',
    ...over,
  };
}
