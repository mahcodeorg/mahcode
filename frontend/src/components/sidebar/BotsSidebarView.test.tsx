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
  MANAGED_SESSIONS_LIMIT,
  botSortRank,
  botsTabIndicator,
} from './BotsSidebarView';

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

    it('renders slim managed sessions only under bots that own them', () => {
      const botsByProject = new Map<string, BotView[]>([
        [
          'p1',
          [
            makeBot('with-tasks', 'p1', { name: 'Worker Bot' }),
            makeBot('empty-bot', 'p1', { name: 'Quiet Bot' }),
          ],
        ],
      ]);
      const managedSessionsByBot = new Map<string, readonly SessionRecord[]>([
        [
          'sess-with-tasks',
          [
            makeManaged('m-idle', 'sess-with-tasks', {
              status: 'idle',
              updated_at: '2026-12-20T19:05:00Z',
            }),
            makeManaged('m-run', 'sess-with-tasks', {
              status: 'running',
              updated_at: '2026-12-20T19:00:00Z',
            }),
            makeManaged('m-fault', 'sess-with-tasks', {
              status: 'faulted',
              updated_at: '2026-12-20T19:10:00Z',
            }),
          ],
        ],
      ]);

      const el = mount(
        <BotsSidebarView
          projects={[projA]}
          botsByProject={botsByProject}
          managedSessionsByBot={managedSessionsByBot}
          activeSessionId="m-idle"
          nowMs={NOW}
        />,
      );

      const lists = el.querySelectorAll('[data-testid="bot-managed-sessions"]');
      expect(lists).toHaveLength(1);
      expect(lists[0]?.getAttribute('data-managed-for')).toBe('with-tasks');

      const rows = [...el.querySelectorAll('[data-testid="bot-managed-session-row"]')];
      // Running sorts first, then most recently updated.
      expect(rows.map((r) => r.getAttribute('data-session-id'))).toEqual([
        'm-run',
        'm-fault',
        'm-idle',
      ]);
      expect(rows[0]?.textContent).toContain('running');
      expect(rows[1]?.textContent).toContain('faulted');
      expect(rows[2]?.textContent).toContain('idle');
      expect(rows[0]?.querySelector('.shimmer-text')).not.toBeNull();
      expect(rows[1]?.querySelector('.text-danger')).not.toBeNull();
      expect(rows[2]?.getAttribute('aria-current')).toBe('true');
      expect(rows[0]?.getAttribute('aria-current')).toBeNull();
    });

    it('invokes onSelectManagedSession when clicking a managed session row', () => {
      const onSelectManagedSession = vi.fn();
      const target = makeManaged('click-me', 'sess-b1', {
        title: 'Build feature',
        status: 'idle',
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
      const el = mount(
        <BotsSidebarView
          projects={[projA]}
          botsByProject={new Map([['p1', [makeBot('b1', 'p1', { name: 'Busy Bot' })]]])}
          managedSessionsByBot={new Map([['sess-b1', seven]])}
          nowMs={NOW}
        />,
      );

      expect(el.querySelectorAll('[data-testid="bot-managed-session-row"]')).toHaveLength(5);
      const toggle = el.querySelector('[data-testid="bot-managed-sessions-toggle"]') as HTMLButtonElement;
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
