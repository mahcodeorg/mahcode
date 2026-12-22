import { describe, expect, it } from 'vitest';
import type { SessionRecord } from '../api/types';
import { checkCombineEligibility } from './combineEligibility';

function makeSession(id: string, overrides: Partial<SessionRecord> = {}): SessionRecord {
  return {
    id,
    project_id: 'proj-1',
    workspace_id: 'ws-1',
    parent_session_id: null,
    agent: 'coder',
    title: `Session ${id}`,
    status: 'idle',
    created_at: '2026-12-20T10:00:00Z',
    updated_at: '2026-12-20T10:00:00Z',
    ...overrides,
  };
}

describe('checkCombineEligibility', () => {
  it('requires at least 2 unique sessions', () => {
    const sessions = [makeSession('a'), makeSession('b')];
    expect(checkCombineEligibility([], sessions)).toMatchObject({ ok: false });
    expect(checkCombineEligibility(['a'], sessions)).toMatchObject({ ok: false });
    expect(checkCombineEligibility(['a', 'a'], sessions)).toMatchObject({ ok: false });
  });

  it('allows >=2 sessions in the same project across different worktrees/workspaces', () => {
    const sessions = [
      makeSession('a', { workspace_id: 'ws-main' }),
      makeSession('b', { workspace_id: 'ws-feat' }),
    ];
    expect(checkCombineEligibility(['a', 'b'], sessions)).toEqual({
      ok: true,
      projectId: 'proj-1',
      sessionIds: ['a', 'b'],
    });
  });

  it('rejects sessions spanning multiple projects', () => {
    const sessions = [
      makeSession('a', { project_id: 'proj-1' }),
      makeSession('b', { project_id: 'proj-2' }),
    ];
    const result = checkCombineEligibility(['a', 'b'], sessions);
    expect(result.ok).toBe(false);
    if (!result.ok) expect(result.reason).toMatch(/same project/i);
  });

  it('rejects when any selected session is running', () => {
    const sessions = [
      makeSession('a', { status: 'idle' }),
      makeSession('b', { status: 'running' }),
    ];
    const result = checkCombineEligibility(['a', 'b'], sessions);
    expect(result.ok).toBe(false);
    if (!result.ok) expect(result.reason).toMatch(/running/i);
  });

  it('rejects when any selected session is a bot backing session', () => {
    const sessions = [makeSession('a'), makeSession('b')];
    const result = checkCombineEligibility(['a', 'b'], sessions, new Set(['b']));
    expect(result.ok).toBe(false);
    if (!result.ok) expect(result.reason).toMatch(/bot/i);
  });

  it('rejects when any selected session is locked by combine, handoff, or migration', () => {
    const sessions = [makeSession('a'), makeSession('b')];
    expect(checkCombineEligibility(['a', 'b'], sessions, new Set(), new Set(['a']))).toMatchObject({
      ok: false,
    });
    expect(
      checkCombineEligibility(['a', 'b'], [
        makeSession('a', { activity: 'combining' }),
        makeSession('b'),
      ]),
    ).toMatchObject({ ok: false });
    expect(
      checkCombineEligibility(['a', 'b'], [
        makeSession('a', { handoff: { model: 'm', override_current: false } }),
        makeSession('b'),
      ]),
    ).toMatchObject({ ok: false });
    expect(
      checkCombineEligibility(['a', 'b'], [
        makeSession('a', {
          combining: {
            job_id: 'j1',
            stage: 'summarizing',
            completed: 1,
            total: 2,
            status: 'summarizing',
          },
        }),
        makeSession('b'),
      ]),
    ).toMatchObject({ ok: false });
  });
});
