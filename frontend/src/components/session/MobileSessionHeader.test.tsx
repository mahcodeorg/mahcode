import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { BotView } from '../../api/bots';
import { SessionHeader, type SessionHeaderProps } from './SessionHeader';

const bot = { id: 'b1', name: 'Docs Keeper', icon: 'avatar:213' } as BotView;

function render(props: Partial<SessionHeaderProps> = {}) {
  return renderToStaticMarkup(
    <SessionHeader
      title="Docs Keeper"
      running={false}
      turnStartedAt={null}
      activeSubagents={0}
      onStop={() => undefined}
      onOpenMenu={() => undefined}
      {...props}
    />,
  );
}

describe('SessionHeader on a phone', () => {
  beforeEach(() => vi.stubGlobal('window', { matchMedia: () => ({ matches: false }) }));
  afterEach(() => vi.unstubAllGlobals());

  it('shows a still bot avatar that opens the overview', () => {
    const html = render({ bot, onOpenOverview: () => undefined });
    expect(html).toContain('bot-avatar-animated');
    expect(html).toContain('data-bot-animate="false"');
    expect(html).toContain('aria-label="Open Docs Keeper overview"');
    expect(html).toContain('aria-label="Open menu"');
  });

  it('shows the provider icon for a session without a bot', () => {
    const html = render({ title: 'Fix relay', model: 'claude-code/sonnet' });
    expect(html).toContain('aria-label="Claude Code"');
    expect(html).not.toContain('bot-avatar-animated');
    expect(html).not.toContain('overview"');
  });

  it('falls back to a generic icon for a native model', () => {
    expect(render({ model: 'openai/gpt' })).toContain('lucide-message-square');
  });

  it.each([
    ['Idle', {}, 'idle'],
    ['Working', { running: true }, 'working'],
    ['Waiting for you', { running: true, asking: true }, 'waiting'],
    ['Compacting', { compacting: true, running: true }, 'compacting'],
  ])('names the %s state in words', (text, props, phase) => {
    const html = render(props);
    expect(html).toMatch(new RegExp(`role="status"[^>]*>${text}`));
    expect(html).toContain(`data-status-dot="${phase}"`);
  });

  it('counts running subagents', () => {
    const html = render({ activeSubagents: 2 });
    expect(html).toContain('Working');
    expect(html).toContain('title="2 subagents"');
  });

  it('keeps the terminal toggle', () => {
    const html = render({ onToggleTerminal: () => undefined, terminalCount: 3 });
    expect(html).toContain('aria-label="Toggle project terminal"');
    expect(html).toContain('>3</span>');
  });

  it('leads back to the owner in place of the menu', () => {
    const html = render({ ownerSession: { title: 'Manager', onOpen: () => undefined } });
    expect(html).toContain('aria-label="Back to Manager"');
    expect(html).toContain('lucide-arrow-left');
    expect(html).not.toContain('Open menu');
    expect(html).not.toContain('>Back to');
  });

  it('keeps the menu for a bot', () => {
    const html = render({ bot, ownerSession: { title: 'Manager', onOpen: () => undefined } });
    expect(html).toContain('aria-label="Open menu"');
    expect(html).not.toContain('Back to Manager');
  });

  it('makes the Compacting badge clickable above the bot overview overlay when onOpenCompaction is provided', () => {
    const html = render({
      bot,
      compacting: true,
      running: true,
      onOpenOverview: () => undefined,
      onOpenCompaction: () => undefined,
    });
    expect(html).toContain('<button type="button" aria-label="Inspect live compaction"');
    expect(html).not.toMatch(/<button[^>]*role="status"/);
    expect(html).toContain('<span role="status">Compacting');
    expect(html).toContain('relative z-10');
  });
});
