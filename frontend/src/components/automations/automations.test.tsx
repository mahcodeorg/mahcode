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
    expect(html.match(/role="switch"/g)).toHaveLength(2);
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
