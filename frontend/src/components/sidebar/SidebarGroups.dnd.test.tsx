// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import type { BotView } from '../../api/bots';
import type { SidebarGroup } from '../../sidebar/workspaceTreeModel';
import { PROJECT_DRAG_TYPE } from '../../sidebar/projectReorder';
import { SidebarGroups } from './SidebarGroups';

const bot = (id: string, project_id: string, created_at: number): BotView => ({
  id,
  project_id,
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
  created_at,
  updated_at: created_at,
  status: 'idle',
  unread: false,
  attention: null,
  context_tokens: 0,
  selected_model: null,
  managed_session_count: 0,
  schedule_count: 0,
  latest_checkpoint: null,
});

const group = (id: string, children?: SidebarGroup[]): SidebarGroup => ({
  key: `project:${id}`,
  label: id,
  project: { id, name: id, path: `/r/${id}`, created_at: '2026-12-01T00:00:00Z' },
  workspaces: [],
  children,
});

const render = (props: { onReorderProjects?: () => void; readOnly?: boolean }) =>
  renderToStaticMarkup(
    <SidebarGroups groups={[group('a', [group('kid')]), group('b')]} collapsed={new Set()} showModels={false} {...props} />,
  );

function dispatchDrag(el: Element, type: string, data: object, clientY: number) {
  const event = new Event(type, { bubbles: true, cancelable: true });
  Object.assign(event, { dataTransfer: data, clientY });
  act(() => {
    el.dispatchEvent(event);
  });
  return event;
}

describe('SidebarGroups project drag and drop', () => {
  it('makes project headers draggable only when reordering is wired', () => {
    expect(render({ onReorderProjects: () => undefined }).match(/draggable="true"/g)).toHaveLength(3);
    expect(render({})).not.toContain('draggable="true"');
    expect(render({ onReorderProjects: () => undefined, readOnly: true })).not.toContain('draggable="true"');
  });

  it('renders nested sub-projects inside the parent section', () => {
    const html = render({});
    expect(html.indexOf('data-project-id="kid"')).toBeGreaterThan(html.indexOf('data-project-id="a"'));
    expect(html.indexOf('data-project-id="kid"')).toBeLessThan(html.indexOf('data-project-id="b"'));
  });

  it('reorders when dropping a project onto another project section body', () => {
    const onReorderProjects = vi.fn();
    const host = document.createElement('div');
    document.body.appendChild(host);
    const root = createRoot(host);
    act(() =>
      root.render(
        <SidebarGroups groups={[group('a'), group('b')]} collapsed={new Set()} showModels={false} onReorderProjects={onReorderProjects} />,
      ),
    );
    const sectionA = host.querySelector<HTMLElement>('section[data-project-id="a"]')!;
    const headerB = host.querySelector<HTMLElement>('section[data-project-id="b"] [draggable="true"]')!;
    vi.spyOn(sectionA, 'getBoundingClientRect').mockReturnValue({
      top: 0,
      bottom: 200,
      height: 200,
      left: 0,
      right: 200,
      width: 200,
      x: 0,
      y: 0,
      toJSON: () => ({}),
    });

    const store = new Map<string, string>();
    const data = {
      setData: vi.fn((k: string, v: string) => store.set(k, v)),
      getData: vi.fn((k: string) => store.get(k) ?? ''),
      types: [PROJECT_DRAG_TYPE],
      effectAllowed: '',
      dropEffect: '',
    };

    dispatchDrag(headerB, 'dragstart', data, 220);
    const over = dispatchDrag(sectionA, 'dragover', data, 40);
    expect(over.defaultPrevented).toBe(true);
    expect(host.querySelector('[data-drop-line="top"]')).not.toBeNull();

    dispatchDrag(sectionA, 'drop', data, 40);
    expect(onReorderProjects).toHaveBeenCalledWith([
      { id: 'b', fields: { sort_order: 0 } },
      { id: 'a', fields: { sort_order: 1 } },
    ]);

    act(() => root.unmount());
    host.remove();
  });

  it('reorders on drop even if dragover did not pre-populate drop state, and nests on header middle', () => {
    const onReorderProjects = vi.fn();
    const host = document.createElement('div');
    document.body.appendChild(host);
    const root = createRoot(host);
    act(() =>
      root.render(
        <SidebarGroups groups={[group('a'), group('b')]} collapsed={new Set()} showModels={false} onReorderProjects={onReorderProjects} />,
      ),
    );
    const headerA = host.querySelector<HTMLElement>('section[data-project-id="a"] [draggable="true"]')!;
    const headerB = host.querySelector<HTMLElement>('section[data-project-id="b"] [draggable="true"]')!;
    vi.spyOn(headerA, 'getBoundingClientRect').mockReturnValue({
      top: 0,
      bottom: 32,
      height: 32,
      left: 0,
      right: 200,
      width: 200,
      x: 0,
      y: 0,
      toJSON: () => ({}),
    });

    const store = new Map<string, string>();
    const data = {
      setData: vi.fn((k: string, v: string) => store.set(k, v)),
      getData: vi.fn((k: string) => store.get(k) ?? ''),
      types: [PROJECT_DRAG_TYPE],
      effectAllowed: '',
      dropEffect: '',
    };

    // Drop on top edge without prior dragover
    dispatchDrag(headerB, 'dragstart', data, 50);
    dispatchDrag(headerA, 'drop', data, 2);
    expect(onReorderProjects).toHaveBeenLastCalledWith([
      { id: 'b', fields: { sort_order: 0 } },
      { id: 'a', fields: { sort_order: 1 } },
    ]);

    // Drop on header middle nests
    dispatchDrag(headerB, 'dragstart', data, 50);
    dispatchDrag(headerA, 'dragover', data, 16);
    dispatchDrag(headerA, 'drop', data, 16);
    expect(onReorderProjects).toHaveBeenLastCalledWith([
      { id: 'b', fields: { parent_project_id: 'a' } },
    ]);

    act(() => root.unmount());
    host.remove();
  });
});

describe('SidebarGroups bot drag and drop inside a project', () => {
  const makeStoreData = () => {
    const store = new Map<string, string>();
    return {
      setData: vi.fn((k: string, v: string) => store.set(k, v)),
      getData: vi.fn((k: string) => store.get(k) ?? ''),
      types: [] as string[],
      effectAllowed: '',
      dropEffect: '',
    };
  };

  it('orders bots by botOrder and supports dragstart -> dragenter -> dragover -> drop including lower half of last bot', () => {
    const onMoveBot = vi.fn();
    const onReorderProjects = vi.fn();
    const botsByProject = new Map([
      ['a', [bot('a1', 'a', 1), bot('a2', 'a', 2), bot('a3', 'a', 3)]],
      ['b', [bot('b1', 'b', 4)]],
    ]);
    const host = document.createElement('div');
    document.body.appendChild(host);
    const root = createRoot(host);
    act(() =>
      root.render(
        <SidebarGroups
          groups={[group('a'), group('b')]}
          collapsed={new Set()}
          showModels={false}
          botsByProject={botsByProject}
          botOrder={['a2', 'a1', 'a3']}
          onMoveBot={onMoveBot}
          onReorderProjects={onReorderProjects}
        />,
      ),
    );

    const aBotIds = [...host.querySelectorAll('section[data-project-id="a"] [data-bot-id]')].map((n) =>
      n.getAttribute('data-bot-id'),
    );
    expect(aBotIds).toEqual(['a2', 'a1', 'a3']);

    const rowA2 = host.querySelector<HTMLElement>('[data-bot-id="a2"]')!;
    const itemA3 = host.querySelector<HTMLElement>('[data-bot-id="a3"]')!.closest<HTMLElement>('[data-testid="bot-item"]')!;
    vi.spyOn(itemA3, 'getBoundingClientRect').mockReturnValue({
      top: 100,
      bottom: 160,
      height: 60,
      left: 0,
      right: 200,
      width: 200,
      x: 0,
      y: 100,
      toJSON: () => ({}),
    });

    const data = makeStoreData();
    dispatchDrag(rowA2, 'dragstart', data, 20);
    const enter = dispatchDrag(itemA3, 'dragenter', data, 145);
    expect(enter.defaultPrevented).toBe(true);
    const over = dispatchDrag(itemA3, 'dragover', data, 145);
    expect(over.defaultPrevented).toBe(true);
    expect(host.querySelector('[data-testid="reorder-drop-line"]')?.getAttribute('data-place')).toBe('after');

    dispatchDrag(itemA3, 'drop', data, 145);
    expect(onMoveBot).toHaveBeenCalledWith(
      { id: 'a2', targetId: 'a3', place: 'after' },
      ['a1', 'a2', 'a3', 'b1'],
    );
    expect(onReorderProjects).not.toHaveBeenCalled();

    act(() => root.unmount());
    host.remove();
  });

  it('does not drop a bot into another project and does not block project drag over bot rows', () => {
    const onMoveBot = vi.fn();
    const onReorderProjects = vi.fn();
    const botsByProject = new Map([
      ['a', [bot('a1', 'a', 1), bot('a2', 'a', 2)]],
      ['b', [bot('b1', 'b', 3)]],
    ]);
    const host = document.createElement('div');
    document.body.appendChild(host);
    const root = createRoot(host);
    act(() =>
      root.render(
        <SidebarGroups
          groups={[group('a'), group('b')]}
          collapsed={new Set()}
          showModels={false}
          botsByProject={botsByProject}
          onMoveBot={onMoveBot}
          onReorderProjects={onReorderProjects}
        />,
      ),
    );

    const rowA1 = host.querySelector<HTMLElement>('[data-bot-id="a1"]')!;
    const itemB1 = host.querySelector<HTMLElement>('[data-bot-id="b1"]')!.closest<HTMLElement>('[data-testid="bot-item"]')!;
    const headerB = host.querySelector<HTMLElement>('section[data-project-id="b"] [draggable="true"]')!;
    const sectionA = host.querySelector<HTMLElement>('section[data-project-id="a"]')!;
    const itemA1 = rowA1.closest<HTMLElement>('[data-testid="bot-item"]')!;

    // Dragging bot a1 onto project b's bot or project b's header does nothing.
    const botData = makeStoreData();
    dispatchDrag(rowA1, 'dragstart', botData, 10);
    expect(dispatchDrag(itemB1, 'dragover', botData, 10).defaultPrevented).toBe(false);
    dispatchDrag(itemB1, 'drop', botData, 10);
    dispatchDrag(headerB, 'drop', botData, 10);
    expect(onMoveBot).not.toHaveBeenCalled();
    expect(onReorderProjects).not.toHaveBeenCalled();
    dispatchDrag(rowA1, 'dragend', botData, 10);

    // Dragging project b over a bot row in project a still reorders project b before a.
    vi.spyOn(sectionA, 'getBoundingClientRect').mockReturnValue({
      top: 0,
      bottom: 200,
      height: 200,
      left: 0,
      right: 200,
      width: 200,
      x: 0,
      y: 0,
      toJSON: () => ({}),
    });
    const projData = makeStoreData();
    dispatchDrag(headerB, 'dragstart', projData, 220);
    const overBot = dispatchDrag(itemA1, 'dragover', projData, 40);
    expect(overBot.defaultPrevented).toBe(true);
    dispatchDrag(itemA1, 'drop', projData, 40);
    expect(onReorderProjects).toHaveBeenCalledWith([
      { id: 'b', fields: { sort_order: 0 } },
      { id: 'a', fields: { sort_order: 1 } },
    ]);

    act(() => root.unmount());
    host.remove();
  });
});
