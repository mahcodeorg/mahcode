import type { ReactElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { SessionRecord } from '../../../api/types';
import type { ToolCard as ToolCardState } from '../../../session/state';
import { ToolCard } from '../ToolCard';
import { AttachedSessionRow } from './AttachedSessionRow';
import { AttachedSessionsContext } from './attachedSession';

const ID = '38b0644a-126d-4342-9ded-0431a7dfc026';

const created = (over: Partial<ToolCardState> = {}): ToolCardState => ({
  callId: 'c1',
  name: 'mcp__local-mahcode__create_session',
  args: { title: 'Build API', model: 'opencode-go/claude-haiku-5-5' },
  output: JSON.stringify({ id: ID, title: 'Build API', agent: 'Code', status: 'idle', selected_model: 'opencode-go/claude-haiku-5-5' }),
  isError: false,
  completed: true,
  ...over,
});

const session = (over: Partial<SessionRecord> = {}): SessionRecord => ({
  id: ID,
  project_id: 'p1',
  parent_session_id: null,
  owner_session_id: 'owner-1',
  agent: 'Code',
  title: 'Build API',
  status: 'idle',
  selected_model: 'opencode-go/claude-haiku-5-5',
  created_at: '2026-01-01T00:00:00Z',
  updated_at: '2026-01-01T00:00:00Z',
  ...over,
});

function withHost(node: ReactElement, sessions: SessionRecord[] = [session()]): string {
  return renderToStaticMarkup(
    <AttachedSessionsContext.Provider value={{ sessions, open: () => undefined }}>{node}</AttachedSessionsContext.Provider>,
  );
}

describe('attached session row', () => {
  it('renders through the tool card dispatcher as a session row, not a quiet row', () => {
    const html = withHost(<ToolCard card={created()} />);
    expect(html).toContain('data-attached-session-state="completed"');
    expect(html).not.toContain('quiet-tool');
    expect(html).toContain('Build API');
    expect(html).toContain('claude-haiku-5-5');
  });

  it('shows a running session with a spinner and shimmer, and opens in the overlay', () => {
    const html = withHost(<AttachedSessionRow card={created()} />, [session({ status: 'running' })]);
    expect(html).toContain('data-attached-session-state="running"');
    expect(html).toContain('animate-spin');
    expect(html).toContain('shimmer-text');
    expect(html).toContain('subagent-working');
    expect(html).toContain('aria-haspopup="dialog"');
    expect(html).toContain(`data-session-id="${ID}"`);
  });

  it('takes its status from the live session list', () => {
    const running = withHost(
      <AttachedSessionRow card={created()} />,
      [session({ status: 'running' })],
    );
    expect(running).toContain('data-attached-session-state="running"');
    expect(running).toContain('shimmer-text');
    const failed = withHost(
      <AttachedSessionRow card={created()} />,
      [session({ status: 'faulted' })],
    );
    expect(failed).toContain('data-attached-session-state="failed"');
    expect(failed).toContain('text-danger');
    const done = withHost(<AttachedSessionRow card={created()} />);
    expect(done).toContain('data-attached-session-state="completed"');
    expect(done).toContain('aria-label="done"');
  });

  it('uses a distinct session icon rather than the subagent bot', () => {
    const html = withHost(<AttachedSessionRow card={created()} />);
    expect(html).not.toContain('lucide-bot');
    expect(html).toContain('lucide-messages-square');
  });

  it('expands to the raw call while the session id is unknown', () => {
    const pending = renderToStaticMarkup(<AttachedSessionRow card={created({ output: null, completed: false })} />);
    expect(pending).toContain('aria-expanded="false"');
    const open = renderToStaticMarkup(<AttachedSessionRow card={created({ output: null, completed: false })} defaultOpen />);
    expect(open).toContain('Arguments');
    expect(open).toContain('Build API');
    expect(open).toContain('Creating session…');
    const failed = renderToStaticMarkup(
      <AttachedSessionRow card={created({ completed: true, isError: true, output: 'boom' })} defaultOpen />,
    );
    expect(failed).toContain('data-attached-session-state="failed"');
    expect(failed).toContain('boom');
  });
});
