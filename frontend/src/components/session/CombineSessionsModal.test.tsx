import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import type { SessionRecord } from '../../api/types';
import { CombineSessionsModal } from './CombineSessionsModal';

const sessions: SessionRecord[] = [
  {
    id: 's1',
    project_id: 'p1',
    workspace_id: 'ws-1',
    parent_session_id: null,
    agent: 'coder',
    title: 'First chat',
    status: 'idle',
    created_at: '2026-12-20T10:00:00Z',
    updated_at: '2026-12-20T10:00:00Z',
  },
  {
    id: 's2',
    project_id: 'p1',
    workspace_id: 'ws-2',
    parent_session_id: null,
    agent: 'coder',
    title: 'Second chat',
    status: 'idle',
    created_at: '2026-12-20T11:00:00Z',
    updated_at: '2026-12-20T11:00:00Z',
  },
];

describe('CombineSessionsModal', () => {
  it('renders selected count, titles, title input, and default checked options without harsh borders', () => {
    const html = renderToStaticMarkup(
      <CombineSessionsModal
        open
        sessions={sessions}
        onConfirm={vi.fn()}
        onCancel={vi.fn()}
      />,
    );
    expect(html).toContain('Combine 2 sessions');
    expect(html).toContain('First chat');
    expect(html).toContain('Second chat');
    expect(html).toContain('placeholder="Combined session (2 sessions)"');
    expect(html).toContain('Delete source sessions after combining');
    expect(html).toContain('Uncheck to archive them instead.');
    expect(html).toContain('Also save lasting knowledge to Memory');
    expect(html).toContain('Across worktrees');
    // Both checkboxes default checked
    const checkedMatches = html.match(/type="checkbox"[^>]*checked=""/g) ?? [];
    expect(checkedMatches.length).toBe(2);
    // Soft tonal aesthetic: no harsh opaque border-border / divide-border lines
    expect(html).not.toContain('divide-border');
    expect(html).not.toContain('border-border');
  });

  it('renders nothing when closed', () => {
    const html = renderToStaticMarkup(
      <CombineSessionsModal
        open={false}
        sessions={sessions}
        onConfirm={vi.fn()}
        onCancel={vi.fn()}
      />,
    );
    expect(html).toBe('');
  });
});
