// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { BotView } from '../../api/bots';
import type { ApiClient } from '../../api/http';
import type { MahcodeSocket } from '../../api/ws';
import { BotsSidebarView } from '../sidebar/BotsSidebarView';
import { BotPreferencesProvider } from './BotPreferences';
import { BotSection } from './BotSection';
import { personalProjects } from './personalProjects';

const bot = (id: string, kind: 'project' | 'personal' = 'project'): BotView =>
  ({
    id,
    kind,
    project_id: kind === 'personal' ? `own-${id}` : 'p1',
    session_id: `s-${id}`,
    name: `Bot ${id}`,
    icon: 'bot',
    color: 'purple',
    instructions: `Instructions of ${id}`,
    folder: kind === 'personal' ? `/home/u/mahcode-bots/${id}` : null,
    auto_compact_tokens: 200_000,
    keep_recent_turns: 5,
    managed_session_count: 0,
    status: 'idle',
    created_at: 1,
  }) as unknown as BotView;

const project = { id: 'p1', name: 'p1', path: '/repo/p1', created_at: '', sort_order: 0 };
const off = () => () => undefined;
const socket = { onMessage: off, onState: off, onResume: off } as unknown as MahcodeSocket;
const pending = () => new Promise<never>(() => undefined);
const api = { workspaceClient: () => ({ request: pending }) } as unknown as ApiClient;

Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });

let root: Root | null = null;

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  document.body.innerHTML = '';
});

function render(
  bots: BotView[],
  children: React.ReactNode,
  onForkBot?: (bot: BotView) => void,
) {
  const actions = {
    onUpdateBot: vi.fn(async () => bots[0]!),
    onDeleteBot: vi.fn(async () => undefined),
  };
  const container = document.body.appendChild(document.createElement('div'));
  root = createRoot(container);
  act(() =>
    root!.render(
      <BotPreferencesProvider
        bots={bots}
        api={api}
        socket={socket}
        models={[]}
        actions={actions}
        onForkBot={onForkBot}
      >
        {children}
      </BotPreferencesProvider>,
    ),
  );
  return actions;
}

const byProject = (bots: BotView[]) => new Map(bots.map((b) => [b.project_id, bots.filter((o) => o.project_id === b.project_id)]));

function sidebar(bots: BotView[], personal: boolean) {
  return (
    <BotsSidebarView
      personal={personal}
      projects={personal ? personalProjects(bots) : [project]}
      botsByProject={byProject(bots)}
      activeSessionId="some-other-chat"
      onMoveBot={vi.fn()}
    />
  );
}

const q = <T extends HTMLElement = HTMLElement>(selector: string) => document.querySelector<T>(selector)!;
const click = (node: Element) => act(() => (node as HTMLElement).click());
const rightClick = (id: string) =>
  act(() => {
    q(`[data-bot-id="${id}"]`).dispatchEvent(
      new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 10, clientY: 10 }),
    );
  });
const items = () => [...document.querySelectorAll('[role="menuitem"]')].map((n) => n.textContent);
const preferences = () =>
  click([...document.querySelectorAll('[role="menuitem"]')].find((n) => n.textContent === 'Preferences')!);
const dialog = () => document.querySelector('[role="dialog"][aria-modal="true"]');

describe.each(['project', 'personal'] as const)('Preferences of a %s bot', (kind) => {
  const personal = kind === 'personal';

  it('opens that bot on General while another chat is open', () => {
    const bots = [bot('a', kind), bot('b', kind)];
    render(bots, sidebar(bots, personal));
    rightClick('b');
    expect(items()).toEqual(['Preferences', 'Copy bot name', 'Move up', 'Move down']);
    expect(document.querySelector('[role="menu"] [role="separator"]')).not.toBeNull();
    preferences();
    expect(dialog()?.querySelector<HTMLInputElement>('input')?.value).toBe('Bot b');
    expect(dialog()?.querySelector('[aria-current="page"]')?.textContent).toBe('General');
    expect(document.querySelector('[role="menu"]')).toBeNull();
  });

  it('is offered with one bot, from the row button', () => {
    const bots = [bot('a', kind)];
    render(bots, sidebar(bots, personal));
    click(q('[data-bot-menu="a"]'));
    expect(items()).toEqual(['Preferences', 'Copy bot name', 'Move up', 'Move down']);
    preferences();
    expect(dialog()?.querySelector<HTMLInputElement>('input')?.value).toBe('Bot a');
  });
});

describe('bot menu without reordering', () => {
  it('has Preferences and Copy bot name when the list cannot be reordered', () => {
    const bots = [bot('a')];
    render(bots, <BotsSidebarView projects={[project]} botsByProject={byProject(bots)} />);
    rightClick('a');
    expect(items()).toEqual(['Preferences', 'Copy bot name']);
    expect(document.querySelector('[role="menu"] [role="separator"]')).toBeNull();
  });

  it.each([false, true])('works in a project’s Bots section (collapsed: %s)', (collapsed) => {
    const bots = [bot('a')];
    render(bots, <BotSection bots={bots} projectLabel="p1" collapsed={collapsed} />);
    rightClick('a');
    expect(items()).toEqual(['Preferences', 'Copy bot name']);
    preferences();
    expect(dialog()?.querySelector<HTMLInputElement>('input')?.value).toBe('Bot a');
  });

  it('includes Fork bot when onForkBot is provided and calls it with the clicked bot', () => {
    const bots = [bot('a'), bot('b')];
    const onForkBot = vi.fn();
    render(bots, sidebar(bots, false), onForkBot);
    rightClick('b');
    expect(items()).toEqual(['Preferences', 'Copy bot name', 'Fork bot', 'Move up', 'Move down']);
    click([...document.querySelectorAll('[role="menuitem"]')].find((n) => n.textContent === 'Fork bot')!);
    expect(onForkBot).toHaveBeenCalledWith(bots[1]);
    expect(document.querySelector('[role="menu"]')).toBeNull();
  });

  it('saves to the bot it was opened for, closes and returns focus', async () => {
    const bots = [bot('a'), bot('b')];
    const actions = render(bots, sidebar(bots, false));
    const opener = q('[data-bot-menu="b"]');
    opener.focus();
    click(opener);
    preferences();
    const name = dialog()!.querySelector<HTMLInputElement>('input')!;
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(name, 'Renamed');
      name.dispatchEvent(new Event('input', { bubbles: true }));
    });
    await act(async () => {
      dialog()!.querySelector('form')!.requestSubmit();
    });
    expect(actions.onUpdateBot).toHaveBeenCalledWith('b', expect.objectContaining({ name: 'Renamed' }));
    expect(dialog()).toBeNull();
    expect(document.activeElement).toBe(opener);
  });
});
