import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { SessionRecord } from '../../api/types';
import type { WorkspaceRecord } from '../../api/workspaces';
import type { SidebarGroup, WorkspaceNode } from '../../sidebar/workspaceTreeModel';
import { ProjectGroupSection } from './ProjectGroupSection';
import { expandedKey, inlineWorkspace, showMoreLabel, splitVisible } from './sessionListModel';
import { SidebarGroups, type SidebarGroupsProps } from './SidebarGroups';
import { WorkspaceCard } from './WorkspaceCard';

function ws(id: string, kind: WorkspaceRecord['kind'], branch: string): WorkspaceRecord {
  return {
    id, project_id: 'p1', path: `/r/${id}`, kind, name: branch, display_name: null, base_ref: null,
    parent_workspace_id: null, created_by_session_id: null, note: '', setup_state: 'none', pinned_at: null,
    archived_at: null, sort_order: 0, last_activity_at: '2026-12-20T20:00:00Z', created_at: '2026-12-01T00:00:00Z',
    git: { branch, ahead: 0, behind: 0, dirty_files: 0, insertions: 4, deletions: 1 },
  };
}

function session(id: string): SessionRecord {
  return {
    id, project_id: 'p1', workspace_id: 'w1', parent_session_id: null, agent: 'coder', title: `Title ${id}`,
    status: 'completed', selected_model: 'anthropic/claude-opus-5.5',
    created_at: '2026-12-20T19:00:00Z', updated_at: '2026-12-20T19:55:00Z',
  };
}

function node(workspace: WorkspaceRecord, sessions: SessionRecord[] = []): WorkspaceNode {
  return { workspace, project: null, sessions, state: 'idle', label: workspace.name, children: [] };
}

function group(workspaces: WorkspaceNode[], withProject = true): SidebarGroup {
  return {
    key: 'p1',
    label: 'mahcode',
    project: withProject ? { id: 'p1', name: 'mahcode', path: '/r', created_at: '2026-12-01T00:00:00Z' } : undefined,
    workspaces,
  };
}

const baseProps: SidebarGroupsProps = { groups: [], collapsed: new Set(), showModels: true };

function render(g: SidebarGroup, collapsed: string[] = []): string {
  const props = { ...baseProps, groups: [g], collapsed: new Set(collapsed), onOpenWorkspaceMenu: () => undefined };
  return renderToStaticMarkup(<ProjectGroupSection group={g} depth={0} sidebar={props} />);
}

describe('inlineWorkspace', () => {
  it('absorbs a single primary workspace into the project header', () => {
    const only = node(ws('w1', 'primary', 'main'));
    expect(inlineWorkspace(group([only]))).toBe(only);
  });

  it('keeps sub-headers for several workspaces, a non-primary one, or a non-project group', () => {
    expect(inlineWorkspace(group([node(ws('w1', 'primary', 'main')), node(ws('w2', 'managed', 'feat'))]))).toBeNull();
    expect(inlineWorkspace(group([node(ws('w2', 'managed', 'feat'))]))).toBeNull();
    expect(inlineWorkspace(group([node(ws('w1', 'primary', 'main'))], false))).toBeNull();
  });
});

describe('project section layout', () => {
  it('renders one primary workspace inline with the branch in the project header', () => {
    const html = render(group([node(ws('w1', 'primary', 'main'), [session('s1')])]));
    expect(html).toContain('data-testid="project-chevron"');
    expect(html).not.toContain('project-avatar');
    expect(html).toContain('data-variant="inline"');
    expect(html).toContain('data-testid="workspace-git"');
    expect(html).toContain('aria-label="Actions for main"');
    expect(html).not.toContain('data-variant="section"');
    expect(html).toContain('Title s1');
  });

  it('renders each workspace as a sub-header when there are several', () => {
    const html = render(group([node(ws('w1', 'primary', 'main'), [session('s1')]), node(ws('w2', 'managed', 'feat/x'))]));
    expect(html.match(/data-variant="section"/g)).toHaveLength(2);
    expect(html).not.toContain('data-variant="inline"');
  });

  it('marks a workspace session list expanded from the synced collapsed set', () => {
    const sessions = ['a', 'b', 'c', 'd', 'e'].map(session);
    const g = group([node(ws('w1', 'primary', 'main'), sessions)]);
    expect(render(g)).toContain('Show 2 more');
    const open = render(g, [expandedKey('w1')]);
    expect(open).toContain('Show less');
    expect(open).toContain('Title e');
  });
});

describe('section headings', () => {
  const g = group([node(ws('w1', 'primary', 'main'), [session('s1')])]);
  const withActions = (readOnly: boolean, grp = g) =>
    renderToStaticMarkup(
      <ProjectGroupSection
        group={grp}
        depth={0}
        sidebar={{ ...baseProps, readOnly, onCreateBot: () => undefined, onNewSession: () => undefined }}
      />,
    );

  it('labels bots and sessions with their + actions', () => {
    const html = withActions(false);
    expect(html).toContain('aria-label="Add a bot to mahcode"');
    expect(html).toContain('aria-label="New session in mahcode"');
  });

  it('drops bots and + when read-only but keeps the sessions label', () => {
    const html = withActions(true);
    expect(html).toContain('data-section-heading="Sessions"');
    expect(html).not.toContain('data-section-heading="Bots"');
    expect(html).not.toContain('New session in');
  });

  it('labels nested worktrees only under the inline workspace', () => {
    const parent = { ...node(ws('w1', 'primary', 'main')), children: [node(ws('c1', 'managed', 'kid'))] };
    expect(withActions(false, group([parent]))).toContain('data-section-heading="Worktrees"');
    const several = group([parent, node(ws('w2', 'managed', 'feat'))]);
    expect(withActions(false, several)).not.toContain('data-section-heading="Worktrees"');
  });
});

describe('show more / show less', () => {
  it('caps at three and reports the hidden count', () => {
    const r = splitVisible([1, 2, 3, 4, 5, 6], false);
    expect(r).toEqual({ visible: [1, 2, 3], hiddenCount: 3, canCollapse: false });
    expect(showMoreLabel(r.hiddenCount)).toBe('Show 3 more');
  });

  it('shows everything and offers Show less once expanded', () => {
    const r = splitVisible([1, 2, 3, 4, 5, 6], true);
    expect(r).toEqual({ visible: [1, 2, 3, 4, 5, 6], hiddenCount: 0, canCollapse: true });
  });

  it('offers no control for short lists', () => {
    expect(splitVisible([1, 2], true).canCollapse).toBe(false);
    expect(splitVisible([1, 2, 3], false).hiddenCount).toBe(0);
  });

  it('renders Show less at the end of an expanded card', () => {
    const sessions = ['a', 'b', 'c', 'd'].map(session);
    const html = renderToStaticMarkup(
      <WorkspaceCard workspace={ws('w1', 'primary', 'main')} sessions={sessions} state="idle" variant="inline" expanded />,
    );
    expect(html).toContain('data-testid="sessions-show-less"');
    expect(html.indexOf('Title d')).toBeLessThan(html.indexOf('Show less'));
  });
});

describe('alternating project stripes', () => {
  const makeGroup = (id: string, label: string, children?: SidebarGroup[]): SidebarGroup => ({
    key: id,
    label,
    project: { id, name: label, path: `/r/${id}`, created_at: '2026-12-01T00:00:00Z' },
    workspaces: [node(ws(`w-${id}`, 'primary', 'main'), [session(`s-${id}`)])],
    children,
  });

  it('alternates data-project-stripe on top-level projects and leaves nested children untinted', () => {
    const nested = makeGroup('p2-child', 'nested-child');
    const groups = [
      makeGroup('p1', 'alpha'),
      makeGroup('p2', 'beta', [nested]),
      makeGroup('p3', 'gamma'),
    ];
    const html = renderToStaticMarkup(
      <SidebarGroups groups={groups} collapsed={new Set()} showModels />,
    );

    const stripes = [...html.matchAll(/data-project-id="([^"]+)"(?:[^>]*data-project-stripe="([^"]+)")?/g)].map(
      (m) => [m[1], m[2] ?? null],
    );
    expect(stripes).toEqual([
      ['p1', 'even'],
      ['p2', 'odd'],
      ['p2-child', null],
      ['p3', 'even'],
    ]);
    expect(html).toContain('space-y-3');
    expect(html).toContain('bg-fg/[0.06]');
    expect(html).toContain('bg-fg/[0.02]');
    expect(html).toContain('border-t-2 border-fg/[0.16]');
    expect(html).toContain('border-t-2 border-fg/[0.12]');
    expect(html).toContain('bg-[color-mix(in_srgb,rgb(var(--fg))_6%,rgb(var(--shell)))]');
    expect(html).toContain('bg-[color-mix(in_srgb,rgb(var(--fg))_2%,rgb(var(--shell)))]');
    const firstSectionMatch = html.match(/<section[^>]*data-project-id="p1"[^>]*>/);
    expect(firstSectionMatch?.[0]).not.toContain('border-t-2');
    expect(html).not.toContain('-mx-2');
  });
});
