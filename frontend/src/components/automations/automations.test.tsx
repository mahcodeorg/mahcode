import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { automation, run } from '../../lib/automations/fixtures.testutil';
import { INITIAL_AUTOMATIONS } from '../../lib/automations/listState';
import { defaultBuilderState, SCHEDULE_MODES } from '../../lib/automations/scheduleBuilder';
import { AutomationList } from './AutomationList';
import { RunStatusPill } from './parts';
import { ScheduleBuilder } from './ScheduleBuilder';
import { previewBlocksSave } from './useSchedulePreview';

const noop = () => {};
const actions = { run: noop, edit: noop, duplicate: noop, remove: noop };
const list = (state: typeof INITIAL_AUTOMATIONS) =>
  renderToStaticMarkup(
    <AutomationList state={state} actions={actions} onOpen={noop} onNew={noop} onToggle={noop} onOpenSession={noop} onRetry={noop} />,
  );

describe('AutomationList', () => {
  it('explains automations when empty', () => {
    const html = list({ status: 'ready', automations: [], error: null });
    expect(html).toContain('Run prompts on a schedule');
    expect(html).toContain('New automation');
    // The explainer is expanded in the empty state, with no disclosure toggle.
    expect(html).toContain('Auto-delete');
    expect(html).not.toContain('How automations work');
  });

  it('collapses the explainer and shows stats once there are automations', () => {
    const html = list({ status: 'ready', automations: [automation()], error: null });
    expect(html).toContain('How automations work');
    expect(html).toContain('aria-expanded="false"');
    expect(html).not.toContain('Auto-delete');
    expect(html).toContain('aria-label="Summary"');
    expect(html).toContain('failed in last 24h');
  });

  it('shows a finished one-time automation as completed', () => {
    const done = automation({ schedule: { type: 'once', at: '2026-11-12T09:00:00Z' }, enabled: false, next_run_at: null, last_run: run() });
    const html = list({ status: 'ready', automations: [done], error: null });
    expect(html).toContain('Completed · ran');
    expect(html).not.toContain('turn on to resume');
  });

  it('asks to update an older daemon', () => {
    expect(list({ status: 'unsupported', automations: [], error: null })).toContain('Update the daemon to use automations');
  });

  it('renders rows with project, schedule, status and a switch', () => {
    const html = list({
      status: 'ready',
      automations: [automation({ last_run: run({ status: 'failed' }) }), automation({ id: 'a2', name: 'Paused one', enabled: false })],
      error: null,
    });
    expect(html).toContain('Morning triage');
    expect(html).toContain('mahcode');
    expect(html).toContain('At 09:00 on weekdays');
    expect(html).toContain('Failed');
    expect(html).toContain('Paused');
    expect(html).toContain('Last run');
    expect(html).toContain('>Active<');
    expect(html.match(/role="switch"/g)).toHaveLength(2);
    expect(html).toContain('aria-label="Enabled"');
  });
});

describe('ScheduleBuilder', () => {
  it.each(SCHEDULE_MODES.map((m) => m.id))('renders %s mode', (mode) => {
    const html = renderToStaticMarkup(<ScheduleBuilder state={{ ...defaultBuilderState('UTC'), mode }} onChange={noop} />);
    expect(html).toContain('role="radiogroup"');
    expect(html).toContain('Time zone');
  });

  it('shows the exact window for interval active hours', () => {
    const state = { ...defaultBuilderState('UTC'), mode: 'interval' as const, windowEnabled: true };
    expect(renderToStaticMarkup(<ScheduleBuilder state={state} onChange={noop} />)).toContain('last run 16:30');
  });
});

describe('preview gating', () => {
  it('blocks save only for invalid schedules', () => {
    expect(previewBlocksSave({ kind: 'ready', preview: { valid: false, error: 'x', description: null, next_runs: [] } })).toBe(true);
    expect(previewBlocksSave({ kind: 'ready', preview: { valid: true, error: null, description: 'd', next_runs: [] } })).toBe(false);
    expect(previewBlocksSave({ kind: 'failed', error: 'bad', unsupported: false, status: 400 })).toBe(true);
    expect(previewBlocksSave({ kind: 'failed', error: 'offline', unsupported: false, status: 0 })).toBe(false);
    expect(previewBlocksSave({ kind: 'failed', error: '404', unsupported: true, status: 404 })).toBe(false);
  });

  it('links the status pill to the run session', () => {
    expect(renderToStaticMarkup(<RunStatusPill run={run()} onOpenSession={noop} />)).toContain('open session');
  });
});
