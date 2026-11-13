import { describe, expect, it } from 'vitest';
import { ApiError } from '../../api/errors';
import { automation, run } from './fixtures.testutil';
import { automationEventOf, automationNames, automationProjects, automationsReducer, INITIAL_AUTOMATIONS } from './listState';

describe('automations reducer', () => {
  const loaded = automationsReducer(INITIAL_AUTOMATIONS, {
    type: 'loaded',
    automations: [automation({ id: 'b', name: 'zeta' }), automation({ id: 'a', name: 'Alpha' })],
  });

  it('loads sorted by name', () => {
    expect(loaded.status).toBe('ready');
    expect(loaded.automations.map((a) => a.id)).toEqual(['a', 'b']);
  });

  it('maps 404/405 to unsupported (update the daemon)', () => {
    for (const status of [404, 405]) {
      const state = automationsReducer(INITIAL_AUTOMATIONS, { type: 'failed', error: new ApiError(`${status}`, status) });
      expect(state.status).toBe('unsupported');
    }
  });

  it('keeps the list on other errors', () => {
    const state = automationsReducer(loaded, { type: 'failed', error: new ApiError('500 boom', 500) });
    expect(state.status).toBe('ready');
    expect(state.automations).toHaveLength(2);
    expect(state.error).toBe('500 boom');
    expect(automationsReducer(INITIAL_AUTOMATIONS, { type: 'failed', error: new Error('offline') }).status).toBe('error');
  });

  it('upserts, removes and records runs', () => {
    const renamed = automationsReducer(loaded, { type: 'upsert', automation: automation({ id: 'b', name: 'Beta' }) });
    expect(renamed.automations.map((a) => a.name)).toEqual(['Alpha', 'Beta']);
    const added = automationsReducer(renamed, { type: 'upsert', automation: automation({ id: 'c', name: 'Gamma' }) });
    expect(added.automations).toHaveLength(3);
    const removed = automationsReducer(added, { type: 'remove', id: 'a' });
    expect(removed.automations.map((a) => a.id)).toEqual(['b', 'c']);
    const ran = automationsReducer(removed, { type: 'run', run: run({ automation_id: 'c', status: 'running' }) });
    expect(ran.automations.find((a) => a.id === 'c')?.last_run?.status).toBe('running');
  });

  it('names and project filters', () => {
    expect(automationNames(loaded.automations).get('a')).toBe('Alpha');
    expect(automationProjects([automation({ project_id: 'p1' }), automation({ project_id: 'p2', project_name: 'web' }), automation()])).toEqual([
      { id: 'p1', name: 'mahcode' },
      { id: 'p2', name: 'web' },
    ]);
  });
});

describe('automation socket events', () => {
  it('recognizes event-wrapped and bare messages', () => {
    expect(automationEventOf({ kind: 'event', type: 'automation_updated', automation_id: 'a1' })).toMatchObject({
      type: 'automation_updated',
      automationId: 'a1',
    });
    const r = run({ automation_id: 'a9' });
    expect(automationEventOf({ kind: 'automation_run', run: r })).toMatchObject({ type: 'automation_run', automationId: 'a9', run: r });
    const a = automation({ id: 'a7' });
    expect(automationEventOf({ kind: 'event', type: 'automation_updated', automation: a })?.automation).toBe(a);
  });

  it('ignores unrelated messages', () => {
    expect(automationEventOf({ kind: 'event', type: 'session_created', session_id: 'x' })).toBeNull();
    expect(automationEventOf({ kind: 'pong' })).toBeNull();
    expect(automationEventOf(null)).toBeNull();
    expect(automationEventOf('automation_run')).toBeNull();
  });
});
