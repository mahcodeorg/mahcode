import { describe, expect, it } from 'vitest';
import type { SessionRecord } from '../api/types';
import { ApiError } from '../api/errors';
import { sessionReducer } from './reducer';
import { initialSessionState, type SessionViewState } from './state';
import { childrenToReconcile, lookupChildren, reconcileEvents } from './reconcileChildren';

const P = 'parent';
const rec = (id: string, status: SessionRecord['status']): SessionRecord =>
  ({ id, project_id: 'p', parent_session_id: P, agent: 'a', title: null, status, created_at: '', updated_at: '' }) as SessionRecord;

function stateWith(): SessionViewState {
  const s = initialSessionState(P);
  return {
    ...s,
    subagents: {
      a: { sessionId: 'a', status: 'running' },
      b: { sessionId: 'b', status: 'completed' },
      c: { sessionId: 'c', status: 'running' },
    },
  };
}

describe('reconcileChildren', () => {
  it('selects only running children', () => {
    expect(childrenToReconcile(stateWith()).sort()).toEqual(['a', 'c']);
  });

  it('maps lookups to status events, treating 404 as completed and skipping errors/running', () => {
    const events = reconcileEvents([
      ['a', rec('a', 'idle')],
      ['c', null],
      ['d', undefined],
      ['e', rec('e', 'running')],
    ]);
    expect(events).toEqual([
      { kind: 'event', type: 'session_status_changed', session_id: 'a', status: 'idle' },
      { kind: 'event', type: 'session_status_changed', session_id: 'c', status: 'completed' },
    ]);
  });

  it('bounds concurrency and classifies 404s', async () => {
    let active = 0;
    let peak = 0;
    const ids = Array.from({ length: 20 }, (_, i) => `s${i}`);
    const results = await lookupChildren(ids, async (id) => {
      active++;
      peak = Math.max(peak, active);
      await new Promise((r) => setTimeout(r, 1));
      active--;
      if (id === 's3') throw new ApiError('404 not found', 404);
      if (id === 's4') throw new Error('network down');
      return rec(id, 'completed');
    });
    expect(peak).toBeLessThanOrEqual(8);
    const map = new Map(results);
    expect(map.size).toBe(20);
    expect(map.get('s3')).toBeNull();
    expect(map.get('s4')).toBeUndefined();
  });

  it('stops stale links spinning when events are applied through the reducer', () => {
    let state = stateWith();
    for (const message of reconcileEvents([['a', rec('a', 'completed')], ['c', null]])) {
      state = sessionReducer(state, { type: 'server', message, now: 1 });
    }
    expect(childrenToReconcile(state)).toEqual([]);
  });
});
