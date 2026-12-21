import { describe, expect, it } from 'vitest';
import type { SessionRecord } from '../api/types';
import { mostRecentSession } from './sessionPicking';

function s(id: string, workspace: string, updated: string, extra: Partial<SessionRecord> = {}): SessionRecord {
  return {
    id,
    project_id: 'p',
    workspace_id: workspace,
    parent_session_id: null,
    agent: 'coder',
    title: id,
    status: 'idle',
    created_at: updated,
    updated_at: updated,
    ...extra,
  };
}

describe('mostRecentSession', () => {
  it('picks the newest top-level session of the workspace', () => {
    const list = [
      s('old', 'w1', '2026-12-01T00:00:00Z'),
      s('new', 'w1', '2026-12-02T00:00:00Z'),
      s('child', 'w1', '2026-12-03T00:00:00Z', { parent_session_id: 'new' }),
      s('arch', 'w1', '2026-12-04T00:00:00Z', { archived_at: '2026-12-04T00:00:00Z' }),
      s('other', 'w2', '2026-12-05T00:00:00Z'),
    ];
    expect(mostRecentSession(list, 'w1')?.id).toBe('new');
    expect(mostRecentSession(list, 'w3')).toBeNull();
  });
});
