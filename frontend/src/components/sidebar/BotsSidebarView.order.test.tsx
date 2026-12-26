// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { BotView } from '../../api/bots';
import type { ProjectRecord } from '../../api/types';
import { BOT_DRAG_TYPE, SESSION_DRAG_TYPE } from '../../tabs/pinnedTabs';
import { BotSection } from '../bots/BotSection';
import { BotsSidebarView, type BotsSidebarViewProps } from './BotsSidebarView';

const project = (id: string): ProjectRecord => ({
  id,
  name: id,
  path: `/repo/${id}`,
  created_at: '2026-12-01T00:00:00Z',
  sort_order: 0,
});

function bot(id: string, created: number, extra: Partial<BotView> = {}): BotView {
  return {
    id,
    project_id: 'p1',
    session_id: `sess-${id}`,
    name: `Bot ${id}`,
    icon: 'bot',
    color: 'purple',
    instructions: '',
    compactor_model: null,
    compactor_prompt: null,
    auto_compact_tokens: 200_000,
    auto_compact_on_idle: false,
    keep_recent_turns: 5,
    created_at: created,
    updated_at: created,
    status: 'idle',
    unread: false,
    attention: null,
    context_tokens: 0,
    selected_model: null,
    managed_session_count: 0,
    schedule_count: 0,
    latest_checkpoint: null,
    ...extra,
  };
}

let root: Root | null = null;
let container: HTMLDivElement | null = null;

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  container?.remove();
  container = null;
});

function render(element: React.ReactElement): HTMLDivElement {
  if (!root) {
    container = document.createElement('div');
    document.body.appendChild(container);
    root = createRoot(container);
  }
  act(() => root!.render(element));
  return container!;
}

const byProject = (bots: BotView[]) => {
  const map = new Map<string, BotView[]>();
  for (const b of bots) map.set(b.project_id, [...(map.get(b.project_id) ?? []), b]);
  return map;
};

function view(bots: BotView[], props: Partial<BotsSidebarViewProps> = {}) {
  return (
    <BotsSidebarView projects={[project('p1'), project('p2')]} botsByProject={byProject(bots)} {...props} />
  );
}

const order = (el: HTMLElement) =>
  [...el.querySelectorAll('[data-bot-id]')].map((n) => n.getAttribute('data-bot-id'));
const item = (el: HTMLElement, id: string) =>
  el.querySelector(`[data-bot-id="${id}"]`)!.closest<HTMLElement>('[data-testid="bot-item"]')!;

const data = { dropEffect: '', setData: vi.fn(), effectAllowed: '' };
function drag(node: Element, type: string, clientY = 0) {
  const event = new Event(type, { bubbles: true, cancelable: true });
  Object.assign(event, { dataTransfer: data, clientY });
  act(() => {
    node.dispatchEvent(event);
  });
  return event;
}

const three = [bot('a', 1), bot('b', 2), bot('c', 3)];

describe('BotsSidebarView order', () => {
  it('follows the saved order, with unlisted bots at the end', () => {
    const el = render(view([...three, bot('d', 4)], { botOrder: ['c', 'gone', 'a', 'b'] }));
    expect(order(el)).toEqual(['c', 'a', 'b', 'd']);
  });

  it('does not move an unread bot when it is opened and read', () => {
    const botOrder = ['a', 'b', 'c'];
    const unread = [three[0]!, three[1]!, bot('c', 3, { unread: true, attention: 'question' })];
    const el = render(view(unread, { botOrder }));
    expect(order(el)).toEqual(['a', 'b', 'c']);

    render(view(three, { botOrder, activeSessionId: 'sess-c' }));
    expect(order(el)).toEqual(['a', 'b', 'c']);
  });

  it('keeps every position through status, activity, rename and compaction', () => {
    const el = render(view(three));
    render(
      view(
        [
          bot('a', 1, { status: 'faulted', name: 'zzz' }),
          bot('b', 2, { updated_at: 9_999, unread: true }),
          bot('c', 3, { status: 'running' }),
        ],
        { compactingSessionIds: new Set(['sess-c']), runningManagedByBot: new Map([['sess-b', 1]]) },
      ),
    );
    expect(order(el)).toEqual(['a', 'b', 'c']);
  });

  it('reorders by dragging, showing where the bot will land, and still opens on click', () => {
    const onMoveBot = vi.fn();
    const onSelectBot = vi.fn();
    const el = render(view(three, { onMoveBot, onSelectBot }));
    const row = el.querySelector<HTMLElement>('[data-bot-id="c"]')!;

    drag(row, 'dragstart');
    // The tab area still gets what it needs.
    expect(data.setData).toHaveBeenCalledWith(SESSION_DRAG_TYPE, 'sess-c');
    expect(data.setData).toHaveBeenCalledWith(BOT_DRAG_TYPE, 'c');
    expect(drag(item(el, 'a'), 'dragover', -1).defaultPrevented).toBe(true);
    expect(el.querySelector('[data-testid="reorder-drop-line"]')?.getAttribute('data-place')).toBe('before');
    drag(item(el, 'a'), 'drop', -1);

    expect(onMoveBot).toHaveBeenCalledWith({ id: 'c', targetId: 'a', place: 'before' }, ['a', 'b', 'c']);
    expect(el.querySelector('[data-testid="reorder-drop-line"]')).toBeNull();
    act(() => row.click());
    expect(onSelectBot).toHaveBeenCalledWith(three[2]);
  });

  it('offers no drop where nothing would change', () => {
    const el = render(view(three, { onMoveBot: vi.fn() }));
    drag(el.querySelector('[data-bot-id="a"]')!, 'dragstart');
    expect(drag(item(el, 'b'), 'dragover', -1).defaultPrevented).toBe(false);
    expect(drag(item(el, 'a'), 'dragover', 1).defaultPrevented).toBe(false);
  });

  it('moves from the row menu past the visible neighbour, naming hidden bots too', () => {
    const onMoveBot = vi.fn();
    const hidden = bot('h', 2, { project_id: 'other' });
    const el = render(view([bot('a', 1), hidden, bot('c', 3)], { onMoveBot }));
    act(() => el.querySelector<HTMLButtonElement>('[data-bot-menu="c"]')!.click());
    const items = [...document.querySelectorAll<HTMLButtonElement>('[role="menuitem"]')];
    expect(items.map((i) => [i.textContent, i.disabled])).toEqual([
      ['Copy bot name', false],
      ['Move up', false],
      ['Move down', true],
    ]);
    act(() => items[1]!.click());
    expect(onMoveBot).toHaveBeenCalledWith({ id: 'c', targetId: 'a', place: 'before' }, ['a', 'h', 'c']);
  });

  it('keeps creation order in the Projects view', () => {
    const el = render(<BotSection bots={[three[2]!, three[0]!, three[1]!]} projectLabel="p1" />);
    expect(order(el)).toEqual(['a', 'b', 'c']);
  });
});
