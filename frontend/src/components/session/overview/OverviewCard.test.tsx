import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { contextView } from '../../../session/telemetry';
import { OverviewCard, type OverviewData } from './OverviewCard';

const data = (over: Partial<OverviewData> = {}): OverviewData => ({
  changes: { added: 452, removed: 3, edits: 4, lastCallId: 'e4' },
  subagents: [
    { callId: 's1', agent: 'reviewer', task: 'Review the diff', state: 'running', ref: { sessionId: 'c1' } },
    { callId: 's2', agent: 'coder', task: 'Fix it', state: 'completed', ref: { sessionId: 'c2' } },
  ],
  mcp: {
    data: [
      { name: 'github', source: 'mahcode global', status: 'connected; discovered 12 tools' },
      { name: 'linear', source: 'claude global', status: 'unavailable: timeout' },
      { name: 'a', source: 's', status: 'connected; discovered 1 tools' },
      { name: 'b', source: 's', status: 'connected; discovered 2 tools' },
      { name: 'c', source: 's', status: 'connected; discovered 3 tools' },
    ],
    loading: false,
    error: null,
    reload: () => undefined, refresh: () => undefined,
  },
  ...over,
});

const render = (d: OverviewData, mode: 'floating' | 'popover' = 'floating') =>
  renderToStaticMarkup(<OverviewCard data={d} mode={mode} onJumpToChange={() => undefined} onOpenChild={() => undefined} onCollapse={() => undefined} />);

describe('OverviewCard', () => {
  // The MCP list is folded unless the user opened it before.
  beforeEach(() => vi.stubGlobal('localStorage', { getItem: (key: string) => (key === 'mahcode.overview.mcp.open' ? '1' : null), setItem: () => undefined }));
  afterEach(() => vi.unstubAllGlobals());

  it('renders changes, subagent counts, and four MCP rows with see-all without a redundant footer', () => {
    const html = render(data());
    expect(html).toContain('+452');
    expect(html).toContain('−3');
    expect(html).toContain('1 running');
    expect(html).toContain('12 tools');
    expect(html).toContain('See all (5)');
    expect(html).not.toContain('>c<');
    expect(html).not.toContain('<footer');
    expect(html).not.toContain('Context window used');
    expect(html).toContain('aria-label="Collapse overview"');
  });

  it('shows empty and loading states', () => {
    const html = render(
      data({
        changes: { added: 0, removed: 0, edits: 0, lastCallId: null },
        subagents: [],
        mcp: { data: null, loading: true, error: null, reload: () => undefined, refresh: () => undefined },
      }),
      'popover',
    );
    expect(html).toContain('No edits yet');
    expect(html).toContain('None');
    expect(html).toContain('Loading…');
    expect(html).not.toContain('Collapse overview');
    expect(html).toContain('Refresh overview');
  });

  it('shows not-started servers as grey with a Check now action', () => {
    const html = render(
      data({
        mcp: {
          data: [{ name: 'yab-browser', source: 'claude global', status: 'not started' }],
          loading: false,
          error: null,
          reload: () => undefined,
          refresh: () => undefined,
        },
      }),
    );
    expect(html).toContain('yab-browser');
    expect(html).toContain('not started');
    expect(html).toContain('aria-label="Not started"');
    expect(html).toContain('bg-faint');
    expect(html).toContain('Check now');
    expect(html).toContain('0/1 connected');
  });

  it('shows a checking state instead of Check now while a live check runs', () => {
    const html = render(
      data({
        mcp: {
          data: [{ name: 'yab-browser', source: 'claude global', status: 'not started' }],
          loading: true,
          checking: true,
          error: null,
          reload: () => undefined,
          refresh: () => undefined,
        },
      }),
    );
    expect(html).toContain('Checking…');
    expect(html).not.toContain('Check now');
  });

  it('keeps Changes folded by default and lists modified files when expanded', () => {
    const withFiles = data({
      fileChanges: [
        { path: 'frontend/src/App.tsx', added: 12, removed: 4, edits: 2, lastCallId: 'e2', diffs: [] },
        { path: 'README.md', added: 3, removed: 0, edits: 1, lastCallId: 'e3', diffs: [] },
      ],
    });
    const foldedHtml = render(withFiles);
    expect(foldedHtml).toContain('aria-expanded="false"');
    expect(foldedHtml).not.toContain('aria-label="Modified files"');

    const html = renderToStaticMarkup(
      <OverviewCard
        data={withFiles}
        mode="floating"
        onJumpToChange={() => {}}
        onOpenChild={() => {}}
        defaultChangesOpen
      />,
    );
    expect(html).toContain('aria-label="Modified files"');
    expect(html).toContain('App.tsx');
    expect(html).toContain('title="frontend/src/App.tsx"');
    expect(html).toContain('+12');
    expect(html).toContain('−4');
    expect(html).toContain('aria-label="Inspect diff for frontend/src/App.tsx"');
    expect(html).toContain('aria-label="Jump to App.tsx in chat"');
    expect(html).toContain('README.md');
  });

  it('renders Sessions section for attached sessions and omits it when empty', () => {
    expect(render(data())).not.toContain('aria-label="Attached sessions"');

    const html = render(
      data({
        attachedSessions: [
          { id: 'a1', title: 'Build API', agent: 'Code', state: 'idle', model: 'gemini-4-hydrogen', createdAt: '2026-01-01T00:00:00Z' },
          { id: 'a2', title: 'Write tests', agent: 'Code', state: 'running', model: 'claude-sonnet-4', createdAt: '2026-01-01T00:01:00Z' },
        ],
      }),
    );
    expect(html).toContain('Sessions');
    expect(html).toContain('aria-label="Attached sessions"');
    expect(html).toContain('Build API');
    expect(html).toContain('Write tests');
    expect(html).toContain('gemini-4-hydrogen');
    expect(html).toContain('claude-sonnet-4');
    expect(html).toContain('bg-working');
    expect(html).toContain('bg-faint');
  });

  it('renders the Managed by bot avatar card and omits the plain Back to row when owned by a bot', () => {
    const html = render(
      data({
        info: {
          view: contextView(20_000, 200_000, null),
          onOpenContext: () => undefined,
          ownerSession: {
            title: 'Manager',
            botIcon: 'avatar:200',
            isBot: true,
            onOpen: () => undefined,
          },
        },
      }),
    );
    expect(html).toContain('bot-avatar-animated');
    expect(html).toContain('h-24 w-24 shrink-0 rounded-2xl');
    expect(html).toContain('Managed by');
    expect(html).toContain('Manager');
    expect(html).toContain('Back to bot');
    expect(html).toContain('bg-gradient-to-b from-accent/90 to-accent');
    expect(html).toContain('data-owner-bot="Manager"');
    expect(html).not.toContain('>Back to<');
    expect(html.indexOf('data-owner-bot="Manager"')).toBeLessThan(html.indexOf('Context'));
  });

  it('keeps the plain Back to row for non-bot owner sessions', () => {
    const html = render(
      data({
        info: {
          view: contextView(20_000, 200_000, null),
          onOpenContext: () => undefined,
          ownerSession: {
            title: 'Parent session',
            onOpen: () => undefined,
          },
        },
      }),
    );
    expect(html).toContain('Back to');
    expect(html).toContain('Parent session');
    expect(html).not.toContain('Managed by');
    expect(html).not.toContain('bot-avatar-animated');
  });
});
