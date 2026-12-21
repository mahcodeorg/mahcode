import { describe, expect, it } from 'vitest';
import type { SystemEvent } from '../api/types';
import { hostReducer, IDLE_HOST, type HostSnapshot } from './hosts';
import { hostInfo, project, session, workspace } from '../testutil/hostFixtures';

const NOW = '2026-12-21T10:00:00Z';
const loaded: HostSnapshot = hostReducer(IDLE_HOST, {
  type: 'loaded',
  projects: [project('p1')],
  workspaces: [workspace('w1', 'p1')],
  sessions: [session('s1', 'p1', 'w1', 'First')],
});
const ev = (event: unknown) => ({ type: 'event' as const, event: event as SystemEvent, nowIso: NOW });

describe('hostReducer connection states', () => {
  it('moves idle -> connecting -> open on load', () => {
    const connecting = hostReducer(IDLE_HOST, { type: 'connecting' });
    expect(connecting.status).toBe('connecting');
    expect(hostReducer(connecting, { type: 'info', info: hostInfo('h') }).info?.id).toBe('h');
    expect(loaded.status).toBe('open');
    expect(loaded.loaded).toBe(true);
  });

  it('records a failure and recovers on the next load', () => {
    const failed = hostReducer(hostReducer(IDLE_HOST, { type: 'connecting' }), { type: 'failed', error: 'boom' });
    expect(failed).toMatchObject({ status: 'error', error: 'boom' });
    expect(hostReducer(failed, { type: 'socket', state: 'closed' }).status).toBe('error');
    expect(hostReducer(failed, { type: 'loaded', projects: [], sessions: [], workspaces: [] }).status).toBe('open');
  });

  it('treats a closed socket after a load as reconnecting and reopens', () => {
    const closed = hostReducer(loaded, { type: 'socket', state: 'closed' });
    expect(closed.status).toBe('connecting');
    expect(closed.sessions).toHaveLength(1);
    expect(hostReducer(closed, { type: 'socket', state: 'open' }).status).toBe('open');
  });

  it('disconnect resets to idle with empty lists', () => {
    expect(hostReducer(loaded, { type: 'reset' })).toEqual(IDLE_HOST);
  });
});

describe('hostReducer event application', () => {
  it('patches session status, title and attention live', () => {
    let s = hostReducer(loaded, ev({ kind: 'event', type: 'session_status_changed', session_id: 's1', status: 'running' }));
    expect(s.sessions[0]?.status).toBe('running');
    s = hostReducer(s, ev({ kind: 'event', type: 'session_renamed', session_id: 's1', title: 'Renamed' }));
    expect(s.sessions[0]?.title).toBe('Renamed');
    s = hostReducer(s, ev({ kind: 'event', type: 'session_attention_changed', session_id: 's1', attention: 'permission' }));
    expect(s.sessions[0]?.attention).toBe('permission');
  });

  it('flags a refresh for an unknown session and drops deleted ones', () => {
    const stale = hostReducer(loaded, ev({ kind: 'event', type: 'session_created', session_id: 'x' }));
    expect(stale.stale).toBe(true);
    const gone = hostReducer(loaded, ev({ kind: 'event', type: 'session_deleted', session_id: 's1' }));
    expect(gone.sessions).toHaveLength(0);
  });

  it('upserts and removes workspaces', () => {
    const added = hostReducer(loaded, ev({ kind: 'event', type: 'workspace_created', workspace: workspace('w2', 'p1') }));
    expect(added.workspaces.map((w) => w.id).sort()).toEqual(['w1', 'w2']);
    const removed = hostReducer(added, ev({ kind: 'event', type: 'workspace_deleted', workspace_id: 'w1', project_id: 'p1' }));
    expect(removed.workspaces.map((w) => w.id)).toEqual(['w2']);
  });
});
