import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import { MAX_BOTS_PER_PROJECT, type BotView } from '../../api/bots';
import { buildProjectAddMenuOptions, ProjectAddMenuItems, ProjectBotStrip } from './ProjectBotStrip';

function makeBot(id: string, overrides: Partial<BotView> = {}): BotView {
  return {
    id,
    project_id: 'p1',
    session_id: `sess-${id}`,
    name: `Bot ${id}`,
    icon: 'bot',
    color: 'purple',
    instructions: 'Manage tasks',
    compactor_model: null,
    compactor_prompt: null,
    auto_compact_tokens: 200_000,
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

describe('ProjectBotStrip', () => {
  it('renders square avatars, status dots, active state, and accessible + menu button when under 4 bots', () => {
    const bots = [
      makeBot('1', { name: 'Alpha', status: 'running', color: 'purple' }),
      makeBot('2', { name: 'Beta', unread: true, color: 'emerald' }),
      makeBot('3', { name: 'Gamma', attention: 'permission', color: 'amber' }),
    ];

    const html = renderToStaticMarkup(
      <ProjectBotStrip
        bots={bots}
        activeSessionId="sess-2"
        projectLabel="mahcode"
        onSelectBot={() => undefined}
        onCreateBot={() => undefined}
        onNewSession={() => undefined}
      />,
    );

    expect(html).toContain('Open bot Alpha, working');
    expect(html).toContain('Open bot Beta, unread');
    expect(html).toContain('Open bot Gamma, needs permission');
    expect(html).toContain('data-bot-status-dot="Working"');
    expect(html).toContain('data-bot-status-dot="Unread reply"');
    expect(html).toContain('data-bot-status-dot="Needs permission"');
    expect(html).toContain('aria-pressed="true"');
    expect(html).toContain('h-12 w-12');
    expect(html).toContain('rounded-xl');
    expect(html).toContain('aria-label="Add bot or session to mahcode"');
    expect(html).toContain('aria-haspopup="menu"');
    expect(html).toContain('aria-expanded="false"');
  });

  it('caps rendered avatars at 4 and keeps + button visible when onNewSession is provided', () => {
    const bots = [makeBot('1'), makeBot('2'), makeBot('3'), makeBot('4'), makeBot('5')];
    const htmlWithSession = renderToStaticMarkup(
      <ProjectBotStrip
        bots={bots}
        projectLabel="mahcode"
        onSelectBot={() => undefined}
        onCreateBot={() => undefined}
        onNewSession={() => undefined}
      />,
    );

    expect(htmlWithSession).toContain('data-bot-id="1"');
    expect(htmlWithSession).toContain('data-bot-id="4"');
    expect(htmlWithSession).not.toContain('data-bot-id="5"');
    expect(htmlWithSession).toContain('aria-label="Add bot or session to mahcode"');

    const htmlWithoutSession = renderToStaticMarkup(
      <ProjectBotStrip
        bots={bots}
        projectLabel="mahcode"
        onSelectBot={() => undefined}
        onCreateBot={() => undefined}
      />,
    );
    expect(htmlWithoutSession).not.toContain('Add bot or session to mahcode');
  });

  it('binds bot session id and renders nothing when empty and readOnly', () => {
    const bot = makeBot('alpha', { name: 'Release', session_id: 'sess-alpha' });
    const html = renderToStaticMarkup(
      <ProjectBotStrip bots={[bot]} onSelectBot={() => undefined} />,
    );
    expect(html).toContain('data-bot-session-id="sess-alpha"');
    expect(html).toContain('Open bot Release, idle');

    const emptyHtml = renderToStaticMarkup(
      <ProjectBotStrip bots={[]} readOnly onCreateBot={() => undefined} onNewSession={() => undefined} />,
    );
    expect(emptyHtml).toBe('');
  });

  it('renders both Add a bot and New session items and invokes callbacks then closes', () => {
    const onCreateBot = vi.fn();
    const onNewSession = vi.fn();
    const onClose = vi.fn();

    const html = renderToStaticMarkup(
      <ProjectAddMenuItems
        atBotLimit={false}
        onCreateBot={onCreateBot}
        onNewSession={onNewSession}
        onClose={onClose}
      />,
    );
    expect(html).toContain('Add a bot');
    expect(html).toContain('New session');
    expect(html).not.toContain('disabled=""');

    const [addBot, newSession] = buildProjectAddMenuOptions({
      atBotLimit: false,
      onCreateBot,
      onNewSession,
      onClose,
    });
    expect(addBot).toBeDefined();
    expect(newSession).toBeDefined();
    expect(addBot?.label).toBe('Add a bot');
    expect(newSession?.label).toBe('New session');

    addBot?.onSelect();
    expect(onCreateBot).toHaveBeenCalledTimes(1);
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(onNewSession).not.toHaveBeenCalled();

    newSession?.onSelect();
    expect(onNewSession).toHaveBeenCalledTimes(1);
    expect(onClose).toHaveBeenCalledTimes(2);
  });

  it('disables Add a bot at max bots while New session remains enabled', () => {
    const onCreateBot = vi.fn();
    const onNewSession = vi.fn();
    const onClose = vi.fn();

    const html = renderToStaticMarkup(
      <ProjectAddMenuItems
        atBotLimit={true}
        onCreateBot={onCreateBot}
        onNewSession={onNewSession}
        onClose={onClose}
      />,
    );
    expect(html).toContain(`Add a bot (max ${MAX_BOTS_PER_PROJECT})`);
    expect(html).toContain('disabled=""');
    expect(html).toContain('New session');

    const [addBot, newSession] = buildProjectAddMenuOptions({
      atBotLimit: true,
      onCreateBot,
      onNewSession,
      onClose,
    });
    expect(addBot?.disabled).toBe(true);
    expect(newSession?.disabled).toBe(false);

    addBot?.onSelect();
    expect(onCreateBot).not.toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();

    newSession?.onSelect();
    expect(onNewSession).toHaveBeenCalledTimes(1);
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
