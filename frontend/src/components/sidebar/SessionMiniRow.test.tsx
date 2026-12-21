import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { SessionRecord } from '../../api/types';
import { SessionMiniRow } from './SessionMiniRow';

function row(patch: Partial<SessionRecord>): string {
  const session = {
    id: 's1',
    project_id: 'p1',
    title: 'Fix login',
    status: 'idle',
    updated_at: '2026-12-20T20:00:00Z',
    ...patch,
  } as SessionRecord;
  return renderToStaticMarkup(<SessionMiniRow session={session} />);
}

describe('SessionMiniRow engine icon', () => {
  it('shows the engine brand icon instead of the status mark for external engines', () => {
    const html = row({ selected_model: 'antigravity/gemini-3-pro' });
    expect(html).toContain('aria-label="Antigravity"');
    expect(html).not.toContain('role="img"');
  });

  it('keeps the status mark for native models', () => {
    const html = row({ selected_model: 'deepseek/deepseek-v4' });
    expect(html).not.toContain('aria-label="Antigravity"');
    expect(html).toContain('role="img"');
  });
});
