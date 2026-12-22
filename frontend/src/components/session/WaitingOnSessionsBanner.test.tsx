import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { SessionRecord } from '../../api/types';
import {
  WaitingOnSessionsBanner,
  runningManagedSessions,
} from './WaitingOnSessionsBanner';

function makeSession(
  id: string,
  overrides: Partial<SessionRecord> = {},
): SessionRecord {
  return {
    id,
    project_id: 'proj-1',
    parent_session_id: null,
    title: `Session ${id}`,
    agent: 'coder',
    status: 'idle',
    created_at: '2026-12-22T12:00:00Z',
    updated_at: '2026-12-22T12:00:00Z',
    owner_session_id: 'owner-1',
    archived_at: null,
    ...overrides,
  };
}

describe('runningManagedSessions', () => {
  it('returns only non-archived running sessions owned by the given parent', () => {
    const sessions = [
      makeSession('w1', { status: 'running', owner_session_id: 'owner-1' }),
      makeSession('w2', { status: 'idle', owner_session_id: 'owner-1' }),
      makeSession('w3', { status: 'running', owner_session_id: 'owner-1', archived_at: '2026-12-22T12:00:00Z' }),
      makeSession('w4', { status: 'running', owner_session_id: 'owner-2' }),
      makeSession('w5', { status: 'faulted', owner_session_id: 'owner-1' }),
      makeSession('w6', { status: 'running', owner_session_id: 'owner-1' }),
    ];

    expect(runningManagedSessions(sessions, 'owner-1').map((s) => s.id)).toEqual(['w1', 'w6']);
    expect(runningManagedSessions(undefined, 'owner-1')).toEqual([]);
    expect(runningManagedSessions(sessions, 'missing')).toEqual([]);
  });
});

describe('WaitingOnSessionsBanner', () => {
  it('renders nothing when no managed sessions are running', () => {
    const html = renderToStaticMarkup(<WaitingOnSessionsBanner sessions={[]} />);
    expect(html).toBe('');
  });

  it('renders singular wording and clickable session pill for 1 running session', () => {
    const html = renderToStaticMarkup(
      <WaitingOnSessionsBanner
        sessions={[makeSession('w1', { title: 'Fix quota bar', status: 'running' })]}
        onOpenSession={() => undefined}
      />,
    );

    expect(html).toContain('data-testid="waiting-on-sessions-banner"');
    expect(html).toContain('data-running-count="1"');
    expect(html).toContain('Waiting on 1 managed session…');
    expect(html).toContain('Fix quota bar');
    expect(html).toContain('<button');
  });

  it('renders plural wording and inline pills for 2 running sessions', () => {
    const html = renderToStaticMarkup(
      <WaitingOnSessionsBanner
        sessions={[
          makeSession('w1', { title: 'Worker A', status: 'running' }),
          makeSession('w2', { title: 'Worker B', status: 'running' }),
        ]}
        onOpenSession={() => undefined}
      />,
    );

    expect(html).toContain('data-running-count="2"');
    expect(html).toContain('Waiting on 2 managed sessions…');
    expect(html).toContain('Worker A');
    expect(html).toContain('Worker B');
  });

  it('collapses session list behind Show toggle when more than 2 sessions are running', () => {
    const html = renderToStaticMarkup(
      <WaitingOnSessionsBanner
        sessions={[
          makeSession('w1', { title: 'Worker A', status: 'running' }),
          makeSession('w2', { title: 'Worker B', status: 'running' }),
          makeSession('w3', { title: 'Worker C', status: 'running' }),
        ]}
        onOpenSession={() => undefined}
      />,
    );

    expect(html).toContain('data-running-count="3"');
    expect(html).toContain('Waiting on 3 managed sessions…');
    expect(html).toContain('aria-expanded="false"');
    expect(html).toContain('Show');
    expect(html).not.toContain('Worker A');
  });
});
