// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { BotView } from '../../api/bots';
import type { ProjectRecord, SessionRecord } from '../../api/types';
import { buildHostSections } from '../../sidebar/hostSections';
import { IDLE_HOST } from '../../store/hosts';
import { hostInfo, project as hostProject, session as hostSession, workspace as hostWorkspace } from '../../testutil/hostFixtures';
import {
  BotsSidebarView,
  botSortRank,
  botsTabIndicator,
} from './BotsSidebarView';
import { MANAGED_SESSIONS_LIMIT, botSessionRows, shortAgo } from './botSessionRows';

const NOW = Date.parse('2026-12-20T20:00:00Z');

const projA: ProjectRecord = {
  id: 'p1',
  name: 'alpha',
  path: '/repo/alpha',
  created_at: '2026-12-01T00:00:00Z',
  sort_order: 0,
};

const projB: ProjectRecord = {
  id: 'p2',
  name: 'beta',
  path: '/repo/beta',
  created_at: '2026-12-01T00:00:00Z',
  sort_order: 1,
};

function makeBot(id: string, projectId: string, overrides: Partial<BotView> = {}): BotView {
  return {
    id,
    project_id: projectId,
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
    updated_at: 100,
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

function makeSession(id: string, projectId: string, lastMessageAt: string): SessionRecord {
  return {
    id,
    project_id: projectId,
    workspace_id: 'w1',
    parent_session_id: null,
    agent: 'coder',
    title: id,
    status: 'idle',
    selected_model: null,
    context_window: 100_000,
    created_at: '2026-12-20T18:00:00Z',
    updated_at: lastMessageAt,
    last_message_at: lastMessageAt,
  };
}

describe('BotsSidebarView', () => {
  it('renders a clean empty state when no bots exist', () => {
    const html = renderToStaticMarkup(
      <BotsSidebarView projects={[projA, projB]} botsByProject={new Map()} nowMs={NOW} />,
    );
    expect(html).toContain('data-testid="bots-sidebar-empty"');
    expect(html).toContain('No bots yet');
    expect(html).not.toContain('data-testid="bots-sidebar-list"');
    expect(html).not.toContain('data-testid="bots-empty-create-btn"');
  });

  it('renders a New bot button and project selector when empty with multiple projects', () => {
    const html = renderToStaticMarkup(
      <BotsSidebarView
        projects={[projA, projB]}
        botsByProject={new Map()}
        onCreateBot={() => undefined}
        nowMs={NOW}
      />,
    );
    expect(html).toContain('data-testid="bots-empty-create-btn"');
    expect(html).toContain('New bot');
    expect(html).toContain('data-testid="bots-empty-project-select"');
    expect(html).toContain('value="p1"');
    expect(html).toContain('value="p2"');
  });

  it('renders a New bot button without a project selector when only one project exists', () => {
    const html = renderToStaticMarkup(
      <BotsSidebarView
        projects={[projA]}
        botsByProject={new Map()}
        onCreateBot={() => undefined}
        nowMs={NOW}
      />,
    );
    expect(html).toContain('data-testid="bots-empty-create-btn"');
    expect(html).not.toContain('data-testid="bots-empty-project-select"');
  });

  it('prompts to add a project first when no projects exist', () => {
    const html = renderToStaticMarkup(
      <BotsSidebarView
        projects={[]}
        botsByProject={new Map()}
        onCreateBot={() => undefined}
        nowMs={NOW}
      />,
    );
    expect(html).toContain('Add a project first to create a bot.');
    expect(html).not.toContain('data-testid="bots-empty-create-btn"');
  });

  it('sorts attention, unread, working/waiting, failed, then idle by recency and name', () => {
    const botsByProject = new Map<string, BotView[]>([
      [
        'p1',
        [
          makeBot('idle-old', 'p1', { name: 'Zeta', updated_at: 100 }),
          makeBot('working', 'p1', { name: 'Runner', status: 'running', updated_at: 200 }),
          makeBot('idle-a', 'p1', { name: 'Alpha', updated_at: 500 }),
        ],
      ],
      [
        'p2',
        [
          makeBot('attn', 'p2', { name: 'Guard', attention: 'permission', updated_at: 50 }),
          makeBot('unread', 'p2', { name: 'Echo', unread: true, updated_at: 60 }),
          makeBot('idle-b', 'p2', { name: 'Bravo', updated_at: 500 }),
          makeBot('waiting', 'p2', { name: 'Waiter', updated_at: 150 }),
          makeBot('faulted', 'p2', { name: 'Broken', status: 'faulted', updated_at: 999 }),
        ],
      ],
    ]);

    const sessions = new Map<string, SessionRecord>([
      ['sess-idle-a', makeSession('sess-idle-a', 'p1', '2026-12-20T19:50:00Z')],
      ['sess-idle-b', makeSession('sess-idle-b', 'p2', '2026-12-20T19:50:00Z')],
      ['sess-idle-old', makeSession('sess-idle-old', 'p1', '2026-12-20T18:00:00Z')],
    ]);

    const html = renderToStaticMarkup(
      <BotsSidebarView
        projects={[projA, projB]}
        botsByProject={botsByProject}
        botSessionsById={sessions}
        runningManagedByBot={new Map([['sess-waiting', 1]])}
        nowMs={NOW}
      />,
    );

    const ids = [...html.matchAll(/data-bot-id="([^"]+)"/g)].map((m) => m[1]);
    expect(ids).toEqual([
      'attn',
      'unread',
      'working',
      'waiting',
      'faulted',
      'idle-a',
      'idle-b',
      'idle-old',
    ]);

    // Muted project label appears next to each bot title.
    expect(html).toContain('data-testid="bot-row-project"');
    expect(html).toContain('>alpha<');
    expect(html).toContain('>beta<');
  });

  it('respects hostFilter when multiple hostSections are provided', () => {
    const sections = buildHostSections({
      servers: [
        { id: 'h1', name: 'Local', baseUrl: 'http://127.0.0.1:4040' },
        { id: 'h2', name: 'Remote', baseUrl: 'http://remote:4040' },
      ],
      activeId: 'h1',
      active: {
        projects: [hostProject('p1', 'alpha')],
        workspaces: [hostWorkspace('w1', 'p1', 'main')],
        sessions: [hostSession('s1', 'p1', 'w1', 'Local')],
        connection: 'open',
      },
      snapshots: {
        h2: {
          ...IDLE_HOST,
          status: 'open',
          loaded: true,
          info: hostInfo('hb', { hostname: 'remote.local' }),
          projects: [hostProject('p2', 'beta')],
          workspaces: [hostWorkspace('w2', 'p2', 'main')],
          sessions: [hostSession('s2', 'p2', 'w2', 'Remote')],
        },
      },
      activeInfo: hostInfo('ha', { is_local_request: true }),
      probes: {},
      authOf: () => ({ kind: 'ok' }) as never,
      collapsed: new Set(),
    });

    const botsByProject = new Map<string, BotView[]>([
      ['p1', [makeBot('b1', 'p1', { name: 'LocalBot' })]],
      ['p2', [makeBot('b2', 'p2', { name: 'RemoteBot' })]],
    ]);

    const html = renderToStaticMarkup(
      <BotsSidebarView
        projects={[]}
        botsByProject={botsByProject}
        hostSections={sections}
        hostFilter={['h2']}
        nowMs={NOW}
      />,
    );
    expect(html).not.toContain('LocalBot');
    expect(html).toContain('RemoteBot');
    expect(html).toContain('>beta<');
  });

  it('computes sort ranks and inactive tab indicator accurately', () => {
    expect(botSortRank(makeBot('1', 'p1', { attention: 'question' }), 0)).toBe(0);
    expect(botSortRank(makeBot('2', 'p1', { unread: true }), 0)).toBe(1);
    expect(botSortRank(makeBot('3', 'p1', { status: 'running' }), 0)).toBe(2);
    expect(botSortRank(makeBot('4', 'p1'), 2)).toBe(2);
    expect(botSortRank(makeBot('5', 'p1', { status: 'faulted' }), 0)).toBe(3);
    expect(botSortRank(makeBot('6', 'p1'), 0)).toBe(4);

    expect(botsTabIndicator(undefined)).toBeNull();
    expect(botsTabIndicator(new Map([['p1', [makeBot('i', 'p1')]]]))).toBeNull();
    expect(
      botsTabIndicator(new Map([['p1', [makeBot('w', 'p1', { status: 'running' })]]])),
    ).toBe('working');
    expect(
      botsTabIndicator(
        new Map([
          ['p1', [makeBot('w', 'p1', { status: 'running' }), makeBot('a', 'p1', { unread: true })]],
        ]),
      ),
    ).toBe('attention');
  });

  describe('managed sessions', () => {
    let container: HTMLDivElement | null = null;
    let root: Root | null = null;

    afterEach(() => {
      if (root) {
        act(() => root!.unmount());
        root = null;
      }
      if (container) {
        container.remove();
        container = null;
      }
    });

    function mount(element: React.ReactElement) {
      container = document.createElement('div');
      document.body.appendChild(container);
      root = createRoot(container);
      act(() => root!.render(element));
      return container;
    }

    function makeManaged(
      id: string,
      ownerSessionId: string,
      overrides: Partial<SessionRecord> = {},
    ): SessionRecord {
      return {
        ...makeSession(id, 'p1', '2026-12-20T19:00:00Z'),
        owner_session_id: ownerSessionId,
        title: `Task ${id}`,
        ...overrides,
      };
    }

    // Hand-made open/close choices outlive a mount, so every test uses its own bot id.
    function view(
      botId: string,
      sessions: readonly SessionRecord[],
      activeSessionId: string | null = null,
    ) {
      return (
        <BotsSidebarView
          projects={[projA]}
          botsByProject={new Map([['p1', [makeBot(botId, 'p1', { name: 'Worker Bot' })]]])}
          managedSessionsByBot={new Map([[`sess-${botId}`, sessions]])}
          activeSessionId={activeSessionId}
          nowMs={NOW}
        />
      );
    }

    const shown = (el: HTMLElement) =>
      [...el.querySelectorAll('[data-testid="bot-managed-session-row"]')].map((r) =>
        r.getAttribute('data-session-id'),
      );
    const toggleOf = (el: HTMLElement) =>
      el.querySelector<HTMLButtonElement>('[data-testid="bot-sessions-toggle"]');
    const click = (node: Element | null | undefined) =>
      act(() => (node as HTMLButtonElement).click());

    const mixed = (owner: string) => [
      makeManaged('m-idle', owner),
      makeManaged('m-run', owner, { status: 'running' }),
      makeManaged('m-fault', owner, { status: 'faulted' }),
      makeManaged('m-ask', owner, { attention: 'permission' }),
    ];

    it('folds idle sessions away and keeps running, failed and waiting ones', () => {
      const el = mount(view('fold', mixed('sess-fold')));
      expect(shown(el)).toEqual(['m-run', 'm-fault', 'm-ask']);

      const toggle = toggleOf(el)!;
      expect(toggle.getAttribute('aria-expanded')).toBe('false');
      expect(toggle.getAttribute('aria-label')).toBe('Worker Bot sessions (4)');
      expect(toggle.parentElement?.closest('button')).toBeNull();
      // The control carries the count, so the row's text does not repeat it.
      expect(el.textContent).not.toContain('4 sessions');

      click(toggle);
      expect(shown(el)).toEqual(['m-run', 'm-idle', 'm-fault', 'm-ask']);
      expect(toggle.getAttribute('aria-expanded')).toBe('true');
      expect(el.querySelector('ul')?.id).toBe(toggle.getAttribute('aria-controls'));
    });

    it('marks each state and shows the time since last activity, not the raw status', () => {
      const el = mount(view('marks', mixed('sess-marks'), 'm-idle'));
      const row = (id: string) => el.querySelector(`[data-session-id="${id}"]`)!;
      expect(row('m-idle').getAttribute('data-state')).toBe('idle');
      expect(row('m-idle').getAttribute('aria-current')).toBe('true');
      expect(row('m-idle').textContent).toBe('Task m-idle1h');
      expect(row('m-run').querySelector('.spinner-ring')).not.toBeNull();
      expect(row('m-run').querySelector('.shimmer-text')).not.toBeNull();
      expect(row('m-fault').querySelector('.text-danger')).not.toBeNull();
      expect(row('m-ask').textContent).toContain('permission');
    });

    it('opens the selected bot and always shows the open session', () => {
      const sessions = [makeManaged('a', 'sess-auto'), makeManaged('b', 'sess-auto')];
      const el = mount(view('auto', sessions));
      expect(shown(el)).toEqual([]);

      act(() => root!.render(view('auto', sessions, 'sess-auto')));
      expect(shown(el)).toEqual(['a', 'b']);

      // Closing by hand wins over selection, but the open session stays listed.
      click(toggleOf(el));
      expect(shown(el)).toEqual([]);
      act(() => root!.render(view('auto', sessions, 'b')));
      expect(shown(el)).toEqual(['b']);
      expect(toggleOf(el)?.getAttribute('aria-expanded')).toBe('false');
    });

    it('remembers a hand-opened list after the sidebar remounts', () => {
      const sessions = [makeManaged('a', 'sess-keep')];
      const el = mount(view('keep', sessions));
      click(toggleOf(el));
      act(() => root!.render(<div />));
      act(() => root!.render(view('keep', sessions)));
      expect(shown(el)).toEqual(['a']);
    });

    it('offers no expand control when there is nothing to fold', () => {
      const el = mount(view('none', []));
      expect(toggleOf(el)).toBeNull();
      expect(el.querySelector('[data-testid="bot-managed-sessions"]')).toBeNull();

      act(() =>
        root!.render(view('none', [makeManaged('a', 'sess-none', { status: 'running' })])),
      );
      expect(toggleOf(el)).toBeNull();
      expect(shown(el)).toEqual(['a']);
    });

    it('keeps a finished session in place while the pointer is over the list', () => {
      const running = makeManaged('a', 'sess-hold', { status: 'running' });
      const el = mount(view('hold', [running]));
      const list = el.querySelector('ul')!;
      act(() => {
        list.dispatchEvent(new MouseEvent('mouseover', { bubbles: true }));
      });
      act(() => root!.render(view('hold', [{ ...running, status: 'idle' }])));
      expect(shown(el)).toEqual(['a']);
      act(() => {
        list.dispatchEvent(new MouseEvent('mouseout', { bubbles: true }));
      });
      expect(shown(el)).toEqual([]);
    });

    it('never limits live sessions and fills the rest with idle ones', () => {
      const sessions = Array.from({ length: 8 }, (_, i) =>
        makeManaged(`s${i}`, 'o', i > 5 ? { status: 'running' } : {}),
      );
      const rows = botSessionRows(sessions, { expanded: true });
      expect(rows.rows.map((s) => s.id)).toEqual(['s0', 's1', 's2', 's6', 's7']);
      expect(rows.hiddenByLimit).toBe(3);
      expect(shortAgo('just now')).toBe('now');
      expect(shortAgo('2 days ago')).toBe('2d');
      expect(shortAgo('13h ago')).toBe('13h');
      expect(shortAgo('1 month ago')).toBe('1mo');
    });

    it('invokes onSelectManagedSession when clicking a managed session row', () => {
      const onSelectManagedSession = vi.fn();
      const target = makeManaged('click-me', 'sess-b1', {
        title: 'Build feature',
        status: 'running',
      });
      const el = mount(
        <BotsSidebarView
          projects={[projA]}
          botsByProject={new Map([['p1', [makeBot('b1', 'p1', { name: 'Builder' })]]])}
          managedSessionsByBot={new Map([['sess-b1', [target]]])}
          onSelectManagedSession={onSelectManagedSession}
          nowMs={NOW}
        />,
      );

      const row = el.querySelector('[data-testid="bot-managed-session-row"]') as HTMLButtonElement;
      expect(row).not.toBeNull();
      act(() => row.click());
      expect(onSelectManagedSession).toHaveBeenCalledTimes(1);
      expect(onSelectManagedSession).toHaveBeenCalledWith(target);
    });

    it('limits managed sessions to 5 and toggles Show more / Show less', () => {
      expect(MANAGED_SESSIONS_LIMIT).toBe(5);
      const seven = Array.from({ length: 7 }, (_, i) =>
        makeManaged(`s-${i}`, 'sess-b1', {
          title: `Worker ${i}`,
          updated_at: `2026-12-20T19:0${i}:00Z`,
        }),
      );
      const el = mount(view('b1', seven, 'sess-b1'));

      expect(el.querySelectorAll('[data-testid="bot-managed-session-row"]')).toHaveLength(5);
      const toggle = el.querySelector('[data-testid="bot-managed-sessions-more"]') as HTMLButtonElement;
      expect(toggle).not.toBeNull();
      expect(toggle.textContent).toBe('Show more (+2)');
      expect(toggle.getAttribute('aria-expanded')).toBe('false');

      act(() => toggle.click());
      expect(el.querySelectorAll('[data-testid="bot-managed-session-row"]')).toHaveLength(7);
      expect(toggle.textContent).toBe('Show less');
      expect(toggle.getAttribute('aria-expanded')).toBe('true');

      act(() => toggle.click());
      expect(el.querySelectorAll('[data-testid="bot-managed-session-row"]')).toHaveLength(5);
      expect(toggle.textContent).toBe('Show more (+2)');
      expect(toggle.getAttribute('aria-expanded')).toBe('false');
    });
  });
});
