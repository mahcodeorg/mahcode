import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { BotView } from '../../api/bots';
import { BotRow } from './BotRow';

function makeBot(overrides: Partial<BotView> = {}): BotView {
  return {
    id: 'b1',
    project_id: 'p1',
    session_id: 'sess-b1',
    name: 'Helper',
    icon: 'bot',
    color: 'purple',
    instructions: 'Help with tasks',
    compactor_model: null,
    compactor_prompt: null,
    auto_compact_tokens: 200_000,
    auto_compact_on_idle: false,
    keep_recent_turns: 5,
    created_at: 1,
    updated_at: 1,
    status: 'idle',
    unread: false,
    attention: null,
    context_tokens: 12_000,
    selected_model: 'anthropic/claude-sonnet-4',
    managed_session_count: 0,
    schedule_count: 0,
    latest_checkpoint: null,
    ...overrides,
  };
}

describe('BotRow notice badge', () => {
  it('renders ! badge for unread idle bots', () => {
    const html = renderToStaticMarkup(<BotRow bot={makeBot({ unread: true })} />);
    expect(html).toContain('data-testid="bot-row-notice-badge"');
    expect(html).toContain('data-notice-kind="update"');
    expect(html).toContain('>!</span>');
  });

  it('renders ? badge for attention (question/permission) and access_waiting bots', () => {
    for (const patch of [
      { attention: 'question' as const },
      { attention: 'permission' as const },
      { access_waiting: 1 },
    ]) {
      const html = renderToStaticMarkup(<BotRow bot={makeBot(patch)} />);
      expect(html).toContain('data-testid="bot-row-notice-badge"');
      expect(html).toContain('data-notice-kind="question"');
      expect(html).toContain('>?</span>');
    }
  });

  it('does not render badge when idle without notice, running, compacting, or summarizing', () => {
    for (const patch of [
      {},
      { status: 'running' as const, unread: true },
      { compacting: true, unread: true },
      { summarizing: true, unread: true },
    ]) {
      const html = renderToStaticMarkup(<BotRow bot={makeBot(patch)} />);
      expect(html).not.toContain('data-testid="bot-row-notice-badge"');
    }
  });
});
