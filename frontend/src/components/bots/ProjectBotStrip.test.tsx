import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import { MAX_BOTS_PER_PROJECT, type BotView } from '../../api/bots';
import { BOT_DRAG_TYPE, SESSION_DRAG_TYPE } from '../../tabs/pinnedTabs';
import {
  buildProjectAddMenuOptions,
  ProjectAddMenuItems,
  ProjectBotStrip,
  writeBotDragData,
} from './ProjectBotStrip';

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

  it('applies animated border classes and waiting/active aria labels', () => {
    const bots = [
      makeBot('run', { name: 'Runner', status: 'running', session_id: 'sess-run' }),
      makeBot('wait', { name: 'Waiter', status: 'idle', session_id: 'sess-wait' }),
      makeBot('idle', { name: 'Idler', status: 'idle', session_id: 'sess-idle' }),
    ];
    const runningManagedByBot = new Map<string, number>([
      ['sess-wait', 2],
    ]);

    const html = renderToStaticMarkup(
      <ProjectBotStrip
        bots={bots}
        runningManagedByBot={runningManagedByBot}
        onSelectBot={() => undefined}
      />,
    );

    expect(html).toContain('data-bot-activity="running"');
    expect(html).toContain('data-bot-activity="waiting"');
    expect(html).toContain('data-bot-activity="idle"');
    expect(html).toContain('bot-border-active');
    expect(html).toContain('bot-border-waiting');
    expect(html).toContain('Open bot Waiter, waiting on 2 sessions');
    expect(html).toContain('data-bot-status-dot="Waiting on 2 sessions"');
    expect(html).toContain('Open bot Runner, working');
    expect(html).toContain('Open bot Idler, idle');
  });

  it('renders distinct compacting state on the bot avatar when session is compacting', () => {
    const bot = makeBot('c1', { name: 'Compactor', session_id: 'sess-c1', status: 'running' });
    const html = renderToStaticMarkup(
      <ProjectBotStrip
        bots={[bot]}
        compactingSessionIds={new Set(['sess-c1'])}
        onSelectBot={() => undefined}
      />,
    );

    expect(html).toContain('data-bot-state="compacting"');
    expect(html).toContain('data-bot-compacting="true"');
    expect(html).toContain('bot-compacting-ring');
    expect(html).toContain('Open bot Compactor, Compacting…');
    expect(html).toContain('aria-label="Compacting…"');
    expect(html).not.toContain('data-bot-status-dot=');
  });

  it('renders pulsing unread and attention rings when idle and clears them when read', () => {
    const bots = [
      makeBot('u1', { name: 'UnreadBot', unread: true, status: 'idle' }),
      makeBot('a1', { name: 'AttnBot', attention: 'question', status: 'idle' }),
      makeBot('r1', { name: 'ClearBot', unread: false, attention: null, status: 'idle' }),
      makeBot('w1', { name: 'RunAttnBot', unread: true, attention: 'permission', status: 'running' }),
    ];

    const html = renderToStaticMarkup(
      <ProjectBotStrip bots={bots} onSelectBot={() => undefined} />,
    );

    expect(html).toContain('data-bot-notice="unread"');
    expect(html).toContain('bot-unread-ring');
    expect(html).toContain('ring-success/80');
    expect(html).toContain('data-bot-notice="attention"');
    expect(html).toContain('bot-attention-ring');
    expect(html).toContain('ring-warn/80');
    expect(html).toContain('bg-success pulse-dot');
    expect(html).toContain('bg-warn pulse-dot');

    const clearedHtml = renderToStaticMarkup(
      <ProjectBotStrip
        bots={[makeBot('r1', { name: 'ClearBot', unread: false, attention: null, status: 'idle' })]}
        onSelectBot={() => undefined}
      />,
    );
    expect(clearedHtml).not.toContain('data-bot-notice=');
    expect(clearedHtml).not.toContain('bot-unread-ring');
    expect(clearedHtml).not.toContain('bot-attention-ring');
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

  it('shows compacting status dot and avatar indicator when bot.compacting is true', () => {
    const bot = makeBot('alpha', { name: 'Manager', status: 'running', compacting: true });
    const html = renderToStaticMarkup(
      <ProjectBotStrip bots={[bot]} onSelectBot={() => undefined} />,
    );
    expect(html).toContain('data-bot-state="compacting"');
    expect(html).toContain('data-bot-compacting="true"');
    expect(html).toContain('bot-compacting-ring');
    expect(html).toContain('Open bot Manager, Compacting…');
    expect(html).toContain('data-compacting="true"');
    expect(html).toContain('aria-label="Compacting…"');
  });

  it('marks bot buttons draggable and writes session/bot drag payload on dragStart', () => {
    const bot = makeBot('drag-1', { name: 'Pinnable', session_id: 'sess-drag-1' });
    const html = renderToStaticMarkup(
      <ProjectBotStrip bots={[bot]} onSelectBot={() => undefined} />,
    );
    expect(html).toContain('draggable="true"');
    expect(html).toContain('data-bot-session-id="sess-drag-1"');

    // Verify the exact drag data written by the button's onDragStart handler.
    const setData = vi.fn();
    const dataTransfer = { setData, effectAllowed: 'none' as DataTransfer['effectAllowed'] };
    writeBotDragData(dataTransfer, bot);

    expect(setData).toHaveBeenCalledWith(SESSION_DRAG_TYPE, 'sess-drag-1');
    expect(setData).toHaveBeenCalledWith(BOT_DRAG_TYPE, 'drag-1');
    expect(dataTransfer.effectAllowed).toBe('move');
  });
});
