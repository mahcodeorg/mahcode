import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import type { BotView } from '../../api/bots';
import type { ApiClient } from '../../api/http';
import type { MahcodeSocket } from '../../api/ws';
import { DraftSessionPane } from './DraftSessionPane';
import { SessionEmptyState } from './SessionEmptyState';
import { Transcript } from './Transcript';

function makeBot(overrides: Partial<BotView> = {}): BotView {
  return {
    id: 'bot-1',
    project_id: 'proj-1',
    session_id: 'sess-1',
    name: 'Release Captain',
    icon: 'bot-7',
    color: 'purple',
    instructions: '# Mission\nCoordinate releases, track notes, and spawn focused workers.',
    compactor_model: 'openai/gpt-4o-mini',
    compactor_prompt: 'Keep decisions and blockers.',
    auto_compact_tokens: 250_000,
    auto_compact_on_idle: true,
    keep_recent_turns: 6,
    created_at: 1000,
    updated_at: 2000,
    status: 'idle',
    unread: false,
    attention: null,
    context_tokens: null,
    selected_model: 'anthropic/claude-sonnet-4',
    managed_session_count: 0,
    schedule_count: 0,
    latest_checkpoint: null,
    ...overrides,
  };
}

describe('SessionEmptyState', () => {
  it('renders rich bot onboarding and infographics for bot sessions', () => {
    const bot = makeBot();
    const html = renderToStaticMarkup(
      <SessionEmptyState
        bot={bot}
        model="anthropic/claude-sonnet-4"
        onOpenCompactorSettings={vi.fn()}
      />,
    );

    expect(html).toContain('data-testid="bot-empty-state"');
    // Bot avatar, name, and instructions snippet
    expect(html).toContain('role="img"');
    expect(html).toContain('aria-label="Release Captain"');
    expect(html).toContain('h-24 w-24');
    expect(html).toContain('Release Captain');
    expect(html).toContain('Ready when you are');
    expect(html).toContain('Coordinate releases, track notes, and spawn focused workers.');

    // Capability cards
    expect(html).toContain('Organization &amp; Notes');
    expect(html).toContain('Built-in Scheduler');
    expect(html).toContain('Sessions &amp; Worktrees');

    // 1h idle auto-compact infographic (enabled state)
    expect(html).toContain('1h Idle Auto-Compact');
    expect(html).toContain('1h idle');
    expect(html).toContain('Enabled');

    // Compaction threshold gauge using passed auto_compact_tokens
    expect(html).toContain('Compaction Threshold');
    expect(html).toContain('250k');
    expect(html).toContain('Keeps last 6 turns');

    // Prompt & sub-agent model setup card + trigger button
    expect(html).toContain('Prompt &amp; Model Setup');
    expect(html).toContain('Utility model settings');
    expect(html).toContain('Custom instructions set');
    expect(html).toContain('custom prompt');

    // Hint chips
    expect(html).toContain('@ file');
    expect(html).toContain('/ command');
  });

  it('prefers the bot description over the instructions summary', () => {
    const html = renderToStaticMarkup(
      <SessionEmptyState bot={makeBot({ description: 'Ships builds and changelogs' })} />,
    );

    expect(html).toContain('Ships builds and changelogs');
    expect(html).not.toContain('Coordinate releases, track notes');
  });

  it('reflects disabled idle auto-compact and fallback threshold cleanly', () => {
    const bot = makeBot({
      instructions: '',
      compactor_model: null,
      compactor_prompt: null,
      auto_compact_tokens: null,
      auto_compact_on_idle: false,
      selected_model: null,
    });
    const html = renderToStaticMarkup(<SessionEmptyState bot={bot} />);

    expect(html).toContain('Off · in bot settings');
    expect(html).toContain('Auto');
    expect(html).toContain('Default role instructions');
    expect(html).toContain('General utility model');
    expect(html).toContain('Configurable per task');
    expect(html).not.toContain('Utility model settings');
    expect(html).toContain('Editable in bot overview');
  });

  it('renders the simplified empty state with logo and compact capability strip for regular sessions', () => {
    const html = renderToStaticMarkup(
      <SessionEmptyState emptyText="Ask a question or open a file." />,
    );

    expect(html).toContain('data-testid="regular-empty-state"');
    expect(html).toContain('mahcode-chevron');
    expect(html).toContain('Ready when you are');
    expect(html).toContain('Ask a question or open a file.');
    expect(html).toContain('Parallel worktrees');
    expect(html).toContain('Smart auto-compaction');
    expect(html).toContain('wt-a');
    expect(html).toContain('wt-b');
    expect(html).toContain('empty-gauge-shimmer');
    expect(html).toContain('Tools &amp; context');
    expect(html).toContain('@ file');
    expect(html).toContain('/ command');

    // Must not render the full bot onboarding cards
    expect(html).not.toContain('data-testid="bot-empty-state"');
    expect(html).not.toContain('1h Idle Auto-Compact');
    expect(html).not.toContain('Built-in Scheduler');
    expect(html).not.toContain('Prompt &amp; Model Setup');
  });

  it('supports a custom title on regular SessionEmptyState', () => {
    const html = renderToStaticMarkup(
      <SessionEmptyState title="New session in mahcode" emptyText="First message starts it." />,
    );

    expect(html).toContain('New session in mahcode');
    expect(html).toContain('First message starts it.');
    expect(html).not.toContain('Ready when you are');
  });

  it('renders SessionEmptyState with custom heading and infographics inside DraftSessionPane', () => {
    const commonProps = {
      api: {} as ApiClient,
      socket: { send: vi.fn() } as unknown as MahcodeSocket,
      server: { id: 'srv-1', name: 'Local', baseUrl: 'http://localhost:3000' },
      draft: {
        workspaceId: 'ws-1',
        projectId: 'proj-1',
      },
      projectPath: '/tmp/mahcode',
      models: [],
      connection: 'open' as const,
      onOpenMenu: vi.fn(),
      onCreated: vi.fn(),
      hideHeader: true,
    };

    const labeledHtml = renderToStaticMarkup(<DraftSessionPane {...commonProps} label="mahcode" />);
    expect(labeledHtml).toContain('data-testid="regular-empty-state"');
    expect(labeledHtml).toContain('mahcode-chevron');
    expect(labeledHtml).toContain('New session in mahcode');
    expect(labeledHtml).toContain('It is created when you send the first message.');
    expect(labeledHtml).toContain('Parallel worktrees');
    expect(labeledHtml).toContain('Smart auto-compaction');
    expect(labeledHtml).toContain('@ file');
    expect(labeledHtml).toContain('/ command');

    const fallbackHtml = renderToStaticMarkup(<DraftSessionPane {...commonProps} label={null} />);
    expect(fallbackHtml).toContain('New session');
    expect(fallbackHtml).not.toContain('New session in ');
  });

  it('delegates Transcript empty state to SessionEmptyState for both bot and regular sessions', () => {
    const regularHtml = renderToStaticMarkup(
      <Transcript items={[]} running={false} retry={null} loaded emptyText="Start coding." />,
    );
    expect(regularHtml).toContain('data-testid="regular-empty-state"');
    expect(regularHtml).toContain('Start coding.');

    const botHtml = renderToStaticMarkup(
      <Transcript items={[]} running={false} retry={null} loaded bot={makeBot({ name: 'Atlas' })} />,
    );
    expect(botHtml).toContain('data-testid="bot-empty-state"');
    expect(botHtml).toContain('Atlas');
  });
});
