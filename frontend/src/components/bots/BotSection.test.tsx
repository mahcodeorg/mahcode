import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import type { BotView } from '../../api/bots';
import type { SessionRecord } from '../../api/types';
import { BOT_DRAG_TYPE, SESSION_DRAG_TYPE } from '../../tabs/pinnedTabs';
import { BotSection, type BotSectionProps } from './BotSection';
import { writeBotDragData } from './botDrag';

const NOW = Date.parse('2026-12-20T20:00:00Z');

function makeBot(id: string, overrides: Partial<BotView> = {}): BotView {
  return {
    id, project_id: 'p1', session_id: `sess-${id}`, name: `Bot ${id}`, icon: 'bot', color: 'purple',
    instructions: 'Manage tasks', compactor_model: null, compactor_prompt: null,
    auto_compact_tokens: 200_000, auto_compact_on_idle: false, keep_recent_turns: 5,
    created_at: 1, updated_at: 1, status: 'idle', unread: false, attention: null,
    context_tokens: 12_000, selected_model: 'anthropic/claude-sonnet-4',
    managed_session_count: 0, schedule_count: 0, latest_checkpoint: null, ...overrides,
  };
}

function session(id: string, overrides: Partial<SessionRecord> = {}): SessionRecord {
  return {
    id, project_id: 'p1', workspace_id: 'w1', parent_session_id: null, agent: 'coder', title: id,
    status: 'idle', selected_model: null, context_window: 100_000,
    created_at: '2026-12-20T18:00:00Z', updated_at: '2026-12-20T19:00:00Z', ...overrides,
  };
}

const render = (bots: BotView[], props: Partial<BotSectionProps> = {}) =>
  renderToStaticMarkup(
    <BotSection
      bots={bots}
      projectLabel="mahcode"
      nowMs={NOW}
      onSelectBot={() => undefined}
      onCreateBot={() => undefined}
      onToggleCollapsed={() => undefined}
      {...props}
    />,
  );

describe('BotSection rows', () => {
  it('shows name, status, role, context, model, counts and last interaction', () => {
    const bot = makeBot('1', {
      name: 'Alpha', status: 'running', description: 'Plans the work',
      managed_session_count: 2, schedule_count: 1,
    });
    const sessions = new Map([['sess-1', session('sess-1', { last_message_at: '2026-12-20T19:54:00Z' })]]);
    const html = render([bot], { sessionsById: sessions, activeSessionId: 'sess-1' });
    expect(html).toContain('aria-label="Open bot Alpha, working"');
    expect(html).toContain('aria-pressed="true"');
    expect(html).toContain('session-card-selected');
    expect(html).toContain('bot-avatar-host');
    expect(html).toContain('h-[52px] w-[52px]');
    expect(html).toContain('>Working<');
    expect(html).toContain('>Plans the work<');
    expect(html).toContain('>12%<');
    expect(html).toContain('gauge-live');
    expect(html).toContain('data-family="claude"');
    expect(html).toContain('2 sessions · 1 schedule');
    expect(html).toContain('>6m ago<');
    expect(html).toContain('title="Last interaction: ');
    expect(html).not.toContain('data-bot-status-dot');
  });

  it('falls back to the row update time and hides the model when asked', () => {
    const sessions = new Map([['sess-1', session('sess-1')]]);
    const html = render([makeBot('1')], { sessionsById: sessions, showModels: false });
    expect(html).toContain('>1h ago<');
    expect(html).not.toContain('data-testid="bot-row-model"');
  });

  it('renders without a session record, omitting only the time', () => {
    const html = render([makeBot('1', { instructions: '' })]);
    expect(html).toContain('data-bot-session-id="sess-1"');
    expect(html).not.toContain('data-testid="bot-row-ago"');
    expect(html).not.toContain('data-testid="bot-row-role"');
    expect(html).not.toContain('data-testid="bot-row-status"');
    expect(html).toContain('draggable="true"');
  });

  it('keeps activity borders, notice rings and the compacting treatment', () => {
    const html = render(
      [
        makeBot('run', { status: 'running' }),
        makeBot('wait'),
        makeBot('attn', { attention: 'question' }),
        makeBot('new', { unread: true }),
      ],
      { runningManagedByBot: new Map([['sess-wait', 2]]) },
    );
    expect(html).toContain('bot-border-active');
    expect(html).toContain('bot-border-waiting');
    expect(html).toContain('bot-attention-ring');
    expect(html).toContain('bot-unread-ring');
    expect(html).toContain('Open bot Bot wait, waiting on 2 sessions');
    const compacting = render([makeBot('c')], { compactingSessionIds: new Set(['sess-c']) });
    expect(compacting).toContain('data-bot-state="compacting"');
    expect(compacting).toContain('bot-compacting-ring');
    expect(compacting).toContain('>Compacting…<');
  });
});

describe('BotSection heading', () => {
  it('shows every bot, expanded or collapsed, and keeps + enabled', () => {
    const bots = Array.from({ length: 20 }, (_, i) => makeBot(`n${i}`, { created_at: i }));
    for (const collapsed of [false, true]) {
      const html = render(bots, { collapsed });
      expect(html.match(/data-bot-id="/g)).toHaveLength(20);
      expect(html).toContain('aria-label="Add a bot to mahcode"');
      expect(html).not.toContain('disabled=""');
    }
  });

  it('offers + alone when there are no bots, and nothing when read-only', () => {
    const empty = render([]);
    expect(empty).toContain('data-section-heading="Bots"');
    expect(empty).toContain('aria-label="Add a bot to mahcode"');
    expect(empty).not.toContain('aria-expanded');
    expect(render([], { readOnly: true })).toBe('');
    const readOnly = render([makeBot('1')], { readOnly: true });
    expect(readOnly).toContain('data-bot-id="1"');
    expect(readOnly).not.toContain('Add a bot');
  });

  it('collapses to small clickable faces with status dots and tooltips', () => {
    const html = render(
      [makeBot('1', { name: 'Alpha', status: 'running' }), makeBot('2', { name: 'Beta' })],
      { collapsed: true, activeSessionId: 'sess-2' },
    );
    expect(html).toContain('aria-expanded="false"');
    expect(html).toContain('data-testid="bot-faces"');
    expect(html).toContain('h-7 w-7');
    expect(html).toContain('title="Alpha (working)"');
    expect(html).toContain('data-bot-status-dot="Working"');
    expect(html).toContain('aria-pressed="true"');
    expect(html).not.toContain('data-testid="bot-row-meta"');
  });
});

it('writes the session and bot drag payload', () => {
  const setData = vi.fn();
  const dataTransfer = { setData, effectAllowed: 'none' as DataTransfer['effectAllowed'] };
  writeBotDragData(dataTransfer, makeBot('d'));
  expect(setData).toHaveBeenCalledWith(SESSION_DRAG_TYPE, 'sess-d');
  expect(setData).toHaveBeenCalledWith(BOT_DRAG_TYPE, 'd');
  expect(dataTransfer.effectAllowed).toBe('move');
});
