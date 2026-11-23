import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { SessionRecord } from '../../../api/types';
import type { RowHandlers } from './rowHandlers';
import { SessionRow } from './SessionRow';

const noop = () => {};

const handlers: RowHandlers = {
  select: noop,
  isUnread: () => false,
  markRead: noop,
  markUnread: noop,
  togglePin: noop,
  toggleArchive: noop,
  rename: noop,
  remove: noop,
  copyId: noop,
  copyResume: noop,
};

const session = (over: Partial<SessionRecord> = {}): SessionRecord => ({
  id: 's1',
  project_id: 'p1',
  parent_session_id: null,
  agent: 'coder',
  title: 'Test session',
  status: 'idle',
  created_at: '2026-01-01T00:00:00Z',
  updated_at: '2026-01-01T00:00:00Z',
  ...over,
});

describe('SessionRow', () => {
  it('renders an animated Spinner with Running label when session is running', () => {
    const html = renderToStaticMarkup(
      <ul>
        <SessionRow session={session({ status: 'running' })} active={false} handlers={handlers} />
      </ul>,
    );
    expect(html).toContain('role="img"');
    expect(html).toContain('aria-label="Running"');
    expect(html).toContain('animate-spin');
    expect(html).not.toContain('pulse-dot');
  });

  it('renders compact timestamp instead of Running spinner when idle', () => {
    const html = renderToStaticMarkup(
      <ul>
        <SessionRow session={session({ status: 'idle' })} active={false} handlers={handlers} />
      </ul>,
    );
    expect(html).not.toContain('aria-label="Running"');
    expect(html).not.toContain('animate-spin');
  });

  it('renders a right-aligned New badge for unread sessions instead of a left-side dot', () => {
    const html = renderToStaticMarkup(
      <ul>
        <SessionRow session={session({ status: 'idle' })} active={false} handlers={{ ...handlers, isUnread: () => true }} />
      </ul>,
    );
    expect(html).toContain('aria-label="Unread"');
    expect(html).toContain('>New<');
    expect(html).not.toContain('left-[18px]');
    expect(html).not.toContain('left-1.5');
  });

  it('renders a right-aligned Error badge for faulted sessions', () => {
    const html = renderToStaticMarkup(
      <ul>
        <SessionRow session={session({ status: 'faulted' })} active={false} handlers={handlers} />
      </ul>,
    );
    expect(html).toContain('aria-label="Faulted"');
    expect(html).toContain('>Error<');
  });
});
