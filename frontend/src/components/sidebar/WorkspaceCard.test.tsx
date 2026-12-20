import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { SessionRecord } from '../../api/types';
import type { WorkspaceRecord } from '../../api/workspaces';
import { formatShortAge } from './SessionMiniRow';
import { WorkspaceCard } from './WorkspaceCard';

const workspace: WorkspaceRecord = {
  id: 'w1',
  project_id: 'p1',
  path: '/repo/mahcode',
  kind: 'primary',
  name: 'main',
  display_name: 'EU Promo Checkout',
  base_ref: null,
  parent_workspace_id: null,
  created_by_session_id: null,
  note: 'Check tax rounding',
  setup_state: 'none',
  pinned_at: null,
  archived_at: null,
  sort_order: 0,
  last_activity_at: '2026-12-20T20:00:00Z',
  created_at: '2026-12-01T00:00:00Z',
  git: {
    branch: 'fix/eu-promo',
    ahead: 2,
    behind: 1,
    dirty_files: 3,
    insertions: 18,
    deletions: 5,
  },
};

function session(id: string, title: string): SessionRecord {
  return {
    id,
    project_id: 'p1',
    workspace_id: 'w1',
    parent_session_id: null,
    agent: 'coder',
    title,
    status: 'completed',
    selected_model: 'anthropic/claude-opus-5.5',
    created_at: '2026-12-20T19:00:00Z',
    updated_at: '2026-12-20T19:55:00Z',
  };
}

describe('WorkspaceCard & SessionMiniRow (§5.2)', () => {
  it('formats short relative ages', () => {
    const now = Date.parse('2026-12-20T20:00:00Z');
    expect(formatShortAge('2026-12-20T19:59:30Z', now)).toBe('now');
    expect(formatShortAge('2026-12-20T19:55:00Z', now)).toBe('5m');
    expect(formatShortAge('2026-12-20T17:00:00Z', now)).toBe('3h');
    expect(formatShortAge('2026-12-18T20:00:00Z', now)).toBe('2d');
  });

  it('renders title, primary badge, branch summary, and caps sessions at 3', () => {
    const html = renderToStaticMarkup(
      <WorkspaceCard
        workspace={workspace}
        sessions={[
          session('s1', 'First'),
          session('s2', 'Second'),
          session('s3', 'Third'),
          session('s4', 'Fourth'),
        ]}
        state="working"
        selected
        nowMs={Date.parse('2026-12-20T20:00:00Z')}
      />,
    );
    expect(html).toContain('EU Promo Checkout');
    expect(html).toContain('primary');
    expect(html).toContain('fix/eu-promo');
    expect(html).toContain('+18');
    expect(html).toContain('−5');
    expect(html).toContain('claude-opus-5.5');
    expect(html).toContain('+1 more');
    expect(html).not.toContain('Fourth');
  });
});
