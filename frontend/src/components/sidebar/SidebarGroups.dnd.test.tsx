import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { SidebarGroup } from '../../sidebar/workspaceTreeModel';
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
});
