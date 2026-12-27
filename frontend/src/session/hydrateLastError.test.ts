import { describe, expect, it } from 'vitest';
import type { SessionRecord } from '../api/types';
import { hydrateSession } from './hydrate';
import { mergeResync } from './resync';
import { initialSessionState } from './state';

const S = '22222222-2222-4222-8222-222222222222';

function record(status: SessionRecord['status'], last_error?: string): SessionRecord {
  return { id: S, project_id: 'p', parent_session_id: null, agent: 'code', title: null, status, last_error, created_at: '', updated_at: '' };
}

const errors = (items: ReturnType<typeof hydrateSession>['items']) =>
  items.flatMap((item) => (item.kind === 'notice' && item.tone === 'error' ? [item.text] : []));

describe('the reason of a failed run', () => {
  it('is shown again after a reload', () => {
    const state = hydrateSession(S, [], record('faulted', 'no such model'), initialSessionState(S), 0);
    expect(errors(state.items)).toEqual(['no such model']);
  });

  it('is not shown once the session is no longer failed', () => {
    const state = hydrateSession(S, [], record('idle', 'old'), initialSessionState(S), 0);
    expect(errors(state.items)).toEqual([]);
  });

  it('is not doubled when the live notice is still there', () => {
    const live = { ...initialSessionState(S), loaded: true, items: [{ kind: 'notice' as const, key: 'notice-0', tone: 'error' as const, text: 'no such model' }] };
    const fresh = hydrateSession(S, [], record('faulted', 'no such model'), live, 0);
    expect(errors(mergeResync(live, fresh, [], false, 0).items)).toEqual(['no such model']);
  });
});
