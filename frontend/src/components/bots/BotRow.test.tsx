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

  it('renders subtle compacted badge and label when compacted_since_read is true on idle bot', () => {
    const html = renderToStaticMarkup(<BotRow bot={makeBot({ compacted_since_read: true })} />);
    expect(html).toContain('data-testid="bot-row-compacted-badge"');
    expect(html).toContain('data-testid="bot-row-status"');
    expect(html).toContain('>Compacted</span>');
    expect(html).not.toContain('data-testid="bot-row-notice-badge"');
  });

  it('hides compacted badge when unread, attention, running, or compacting', () => {
    for (const patch of [
      { compacted_since_read: true, unread: true },
      { compacted_since_read: true, attention: 'question' as const },
      { compacted_since_read: true, status: 'running' as const },
      { compacted_since_read: true, compacting: true },
    ]) {
      const html = renderToStaticMarkup(<BotRow bot={makeBot(patch)} />);
      expect(html).not.toContain('data-testid="bot-row-compacted-badge"');
    }
  });

  it('wraps trailing badge and hover-only menu spacer in a single gap-1.5 container', () => {
    const htmlWithMenu = renderToStaticMarkup(
      <BotRow bot={makeBot({ unread: true })} onMenu={() => {}} />,
    );
    expect(htmlWithMenu).toContain('data-testid="bot-row-trailing-badge"');
    expect(htmlWithMenu).toContain(
      'class="flex shrink-0 items-center gap-1.5"',
    );
    expect(htmlWithMenu).toContain(
      'w-5 shrink-0 can-hover:hidden can-hover:group-focus-within/bot:block can-hover:group-hover/bot:block',
    );

    const htmlWithCompactedAndMenu = renderToStaticMarkup(
      <BotRow bot={makeBot({ compacted_since_read: true })} onMenu={() => {}} />,
    );
    expect(htmlWithCompactedAndMenu).toContain('data-testid="bot-row-trailing-badge"');
    expect(htmlWithCompactedAndMenu).toContain('data-testid="bot-row-compacted-badge"');
    expect(htmlWithCompactedAndMenu).toContain(
      'w-5 shrink-0 can-hover:hidden can-hover:group-focus-within/bot:block can-hover:group-hover/bot:block',
    );
  });

  it('uses an always-visible w-8 spacer inside the trailing badge container when sessionsToggle is present', () => {
    const html = renderToStaticMarkup(
      <BotRow
        bot={makeBot({ unread: true })}
        onMenu={() => {}}
        sessionsToggle={{ count: 2, expanded: false, controlsId: 'c1', onToggle: () => {} }}
      />,
    );
    expect(html).toContain('data-testid="bot-row-trailing-badge"');
    expect(html).toContain('class="w-8 shrink-0"');
    expect(html).not.toContain('w-5 shrink-0 can-hover:hidden');
  });
});
