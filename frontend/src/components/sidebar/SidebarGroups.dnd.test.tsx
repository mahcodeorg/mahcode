// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import type { SidebarGroup } from '../../sidebar/workspaceTreeModel';
import { PROJECT_DRAG_TYPE } from '../../sidebar/projectReorder';
import { SidebarGroups } from './SidebarGroups';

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
