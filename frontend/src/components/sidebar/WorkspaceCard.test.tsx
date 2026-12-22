import type { ReactElement, ReactNode } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import type { SessionRecord } from '../../api/types';
import type { WorkspaceRecord } from '../../api/workspaces';
import type { WorkspaceNode } from '../../sidebar/workspaceTreeModel';
import { formatAgo } from './SessionMiniRow';
import { callComponent } from '../../testutil/callComponent';
import { ChildWorkspaceCard, WorkspaceCard } from './WorkspaceCard';

const workspace: WorkspaceRecord = {
  id: 'w1',
  project_id: 'p1',
  path: '/repo/mahcode',
  kind: 'primary',
  name: 'main',
  display_name: 'EU Promo Checkout',
  base_ref: null,
  parent_workspace_id: null,
  created_by_session_id: null,
  note: 'Check tax rounding',
  setup_state: 'none',
  pinned_at: null,
  archived_at: null,
  sort_order: 0,
  last_activity_at: '2026-12-20T20:00:00Z',
  created_at: '2026-12-01T00:00:00Z',
  git: {
    branch: 'fix/eu-promo',
    ahead: 2,
    behind: 1,
    dirty_files: 3,
    insertions: 18,
    deletions: 5,
  },
};

function session(id: string, title: string): SessionRecord {
  return {
    id,
    project_id: 'p1',
    workspace_id: 'w1',
    parent_session_id: null,
    agent: 'coder',
    title,
    status: 'completed',
    selected_model: 'anthropic/claude-opus-5.5',
    created_at: '2026-12-20T19:00:00Z',
    updated_at: '2026-12-20T19:55:00Z',
  };
}

describe('WorkspaceCard & SessionMiniRow (§5.2)', () => {
  it('formats short relative ages', () => {
    const now = Date.parse('2026-12-20T20:00:00Z');
    expect(formatAgo('2026-12-20T19:59:30Z', now)).toBe('just now');
    expect(formatAgo('2026-12-20T19:55:00Z', now)).toBe('5m ago');
    expect(formatAgo('2026-12-19T21:00:00Z', now)).toBe('23h ago');
    expect(formatAgo('2026-12-19T20:00:00Z', now)).toBe('1 day ago');
    expect(formatAgo('2026-12-15T20:00:00Z', now)).toBe('5 days ago');
    expect(formatAgo('2026-10-20T20:00:00Z', now)).toBe('2 months ago');
    expect(formatAgo(null, now)).toBe('');
  });

  it('renders the sub-header, branch summary, and caps sessions at 3', () => {
    const html = renderToStaticMarkup(
      <WorkspaceCard
        workspace={workspace}
        sessions={[
          session('s1', 'First'),
          session('s2', 'Second'),
          session('s3', 'Third'),
          session('s4', 'Fourth'),
        ]}
        state="working"
        selected
        nowMs={Date.parse('2026-12-20T20:00:00Z')}
      />,
    );
    expect(html).toContain('EU Promo Checkout');
    expect(html).toContain('data-variant="section"');
    expect(html).not.toContain('>primary<');
    expect(html).toContain('fix/eu-promo');
    expect(html).toContain('+18');
    expect(html).toContain('−5');
    expect(html).toContain('opus 5.5');
    expect(html).toContain('Show 1 more');
    expect(html).not.toContain('Fourth');
  });

  function makeChildNode(childSessions: SessionRecord[]): WorkspaceNode {
    const childWorkspace: WorkspaceRecord = {
      ...workspace,
      id: 'w-child',
      kind: 'managed',
      name: 'worker-1',
      display_name: 'Worker One',
      parent_workspace_id: 'w1',
      git: {
        branch: 'mahcode/worker-1',
        ahead: 0,
        behind: 0,
        dirty_files: 0,
        insertions: 0,
        deletions: 0,
      },
    };
    return {
      workspace: childWorkspace,
      project: null,
      sessions: childSessions,
      state: 'working',
      label: 'Worker One',
      children: [],
    };
  }

  function findElement(
    node: ReactNode,
    predicate: (el: ReactElement<Record<string, unknown>>) => boolean,
  ): ReactElement<Record<string, unknown>> | null {
    if (Array.isArray(node)) {
      for (const item of node) {
        const found = findElement(item, predicate);
        if (found) return found;
      }
      return null;
    }
    if (node && typeof node === 'object' && 'type' in node && 'props' in node) {
      const el = node as ReactElement<Record<string, unknown>>;
      if (predicate(el)) return el;
      return findElement(el.props.children as ReactNode, predicate);
    }
    return null;
  }

  it('renders child workspace indented with title, branch, and hides ↗ without onOpenInSplit', () => {
    const childSession = { ...session('s-child', 'Worker task'), workspace_id: 'w-child' };
    const html = renderToStaticMarkup(
      <WorkspaceCard
        workspace={workspace}
        sessions={[session('s1', 'Coordinator')]}
        state="working"
        childWorkspaces={[makeChildNode([childSession])]}
        nowMs={Date.parse('2026-12-20T20:00:00Z')}
      />,
    );
    expect(html).toContain('pl-[18px]');
    expect(html).toContain('Worker One');
    expect(html).toContain('mahcode/worker-1');
    expect(html).not.toContain('Open worker in split');
  });

  it('shows ↗ when onOpenInSplit is provided, calls it with most recent session id, and does not select card', () => {
    const olderSession: SessionRecord = {
      ...session('s-old', 'Older'),
      workspace_id: 'w-child',
      updated_at: '2026-12-20T19:00:00Z',
    };
    const newerSession: SessionRecord = {
      ...session('s-new', 'Newer'),
      workspace_id: 'w-child',
      updated_at: '2026-12-20T19:59:00Z',
    };
    const child = makeChildNode([olderSession, newerSession]);
    const onOpenInSplit = vi.fn();
    const onSelectWorkspace = vi.fn();

    const html = renderToStaticMarkup(
      <WorkspaceCard
        workspace={workspace}
        sessions={[]}
        state="working"
        childWorkspaces={[child]}
        onOpenInSplit={onOpenInSplit}
        onSelectWorkspace={onSelectWorkspace}
      />,
    );
    expect(html).toContain('Open worker in split');

    const tree = callComponent(ChildWorkspaceCard, { child, onOpenInSplit, onSelectWorkspace });
    const splitButton = findElement(
      tree,
      (el) => el.type === 'button' && el.props['aria-label'] === 'Open worker in split',
    );
    expect(splitButton).not.toBeNull();

    const stopPropagation = vi.fn();
    const onClick = splitButton!.props.onClick as (e: { stopPropagation: () => void }) => void;
    onClick({ stopPropagation });

    expect(stopPropagation).toHaveBeenCalledTimes(1);
    expect(onOpenInSplit).toHaveBeenCalledWith('s-new');
    expect(onSelectWorkspace).not.toHaveBeenCalled();
  });

  it('keeps workspace actions and split action buttons keyboard-accessible (no display:none)', () => {
    const child = makeChildNode([{ ...session('s-child', 'Worker task'), workspace_id: 'w-child' }]);
    const html = renderToStaticMarkup(
      <WorkspaceCard
        workspace={workspace}
        sessions={[]}
        state="working"
        childWorkspaces={[child]}
        onOpenWorkspaceMenu={() => undefined}
        onOpenInSplit={() => undefined}
      />,
    );
    expect(html).toContain('aria-label="Actions for EU Promo Checkout"');
    expect(html).toContain('group-focus-within/card:opacity-100');
    expect(html).toContain('group-focus-within/child:opacity-100');
    expect(html).toContain('focus-visible:opacity-100');
    expect(html).not.toContain('group-hover/card:flex');
    expect(html).not.toContain('group-hover/child:flex');
  });
});
