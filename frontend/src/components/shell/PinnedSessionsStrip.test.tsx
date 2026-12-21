import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { SessionRecord } from '../../api/types';
import { PinnedSessionsStrip, pinnedSessions } from './PinnedSessionsStrip';

const s = (id: string, extra: Partial<SessionRecord> = {}) =>
  ({ id, title: `T-${id}`, status: 'idle', workspace_id: 'w', pinned_at: null, ...extra }) as unknown as SessionRecord;

describe('PinnedSessionsStrip', () => {
  const list = [s('b', { pinned_at: '2026-01-02T00:00:00Z' }), s('a', { pinned_at: '2026-01-01T00:00:00Z' }), s('c'), s('d', { pinned_at: '2026-01-03T00:00:00Z', archived_at: '2026-01-04T00:00:00Z' })];

  it('sorts pinned sessions by pinned_at and skips archived ones', () => {
    expect(pinnedSessions(list).map((x) => x.id)).toEqual(['a', 'b']);
  });

  it('renders chips in order with unpin buttons and highlights the active one', () => {
    const html = renderToStaticMarkup(<PinnedSessionsStrip sessions={list} activeId="a" onOpen={() => {}} onTogglePin={() => {}} />);
    expect(html.indexOf('T-a')).toBeLessThan(html.indexOf('T-b'));
    expect(html).not.toContain('T-c');
    expect(html).toContain('aria-label="Unpin T-b"');
    expect(html).toContain('data-active="true"');
  });

  it('shows no hint until a session is dragged', () => {
    const html = renderToStaticMarkup(<PinnedSessionsStrip sessions={[s('c')]} activeId={null} onOpen={() => {}} onTogglePin={() => {}} />);
    expect(html).not.toContain('Drop here to pin');
    expect(html).toContain('data-testid="pinned-strip"');
  });
});
