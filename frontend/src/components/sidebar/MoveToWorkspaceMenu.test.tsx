import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { WorkspaceRecord } from '../../api/workspaces';
import { MoveToWorkspaceMenu } from './MoveToWorkspaceMenu';

function makeWorkspace(overrides: Partial<WorkspaceRecord> & { id: string; name: string }): WorkspaceRecord {
  return {
    project_id: 'p1',
    path: `/repo/${overrides.name}`,
    kind: 'managed',
    display_name: null,
    base_ref: null,
    parent_workspace_id: null,
    created_by_session_id: null,
    note: '',
    setup_state: 'ok',
    pinned_at: null,
    archived_at: null,
    sort_order: null,
    last_activity_at: '2026-12-20T21:00:00Z',
    created_at: '2026-12-20T20:00:00Z',
    git: {
      branch: `mahcode/${overrides.name}`,
      ahead: 0,
      behind: 0,
      dirty_files: 0,
      insertions: 0,
      deletions: 0,
    },
    ...overrides,
  };
}

describe('MoveToWorkspaceMenu (§4.5, E4-X1)', () => {
  const workspaces: WorkspaceRecord[] = [
    makeWorkspace({ id: 'ws-primary', name: 'main', kind: 'primary', git: { branch: 'main', ahead: 0, behind: 0, dirty_files: 0, insertions: 0, deletions: 0 } }),
    makeWorkspace({ id: 'ws-feat', name: 'eu-promo', display_name: 'EU Promo' }),
    makeWorkspace({ id: 'ws-nogit', name: 'scratch', git: null }),
  ];

  it('renders nothing when closed', () => {
    const html = renderToStaticMarkup(
      <MoveToWorkspaceMenu
        open={false}
        sessionTitle="Refactor parser"
        currentWorkspaceId="ws-primary"
        workspaces={workspaces}
        onMove={() => {}}
        onClose={() => {}}
      />,
    );
    expect(html).toBe('');
  });

  it('renders accessible dialog listing candidate workspaces with badges and branches', () => {
    const html = renderToStaticMarkup(
      <MoveToWorkspaceMenu
        open
        sessionTitle="Refactor parser"
        currentWorkspaceId="ws-primary"
        workspaces={workspaces}
        onMove={() => {}}
        onClose={() => {}}
      />,
    );
    expect(html).toContain('role="dialog"');
    expect(html).toContain('aria-modal="true"');
    expect(html).toContain('Refactor parser');
    expect(html).toContain('primary');
    expect(html).toContain('EU Promo');
    expect(html).toContain('mahcode/eu-promo');
    expect(html).toContain('scratch');
    expect(html).toContain('aria-current="true"');
    expect(html).not.toContain('Stop the session before moving it.');
    // Only the current workspace button is disabled
    const disabledMatches = html.match(/disabled=""/g) ?? [];
    expect(disabledMatches).toHaveLength(1);
  });

  it('shows muted notice and disables all workspace buttons when disabled is true', () => {
    const html = renderToStaticMarkup(
      <MoveToWorkspaceMenu
        open
        sessionTitle="Refactor parser"
        currentWorkspaceId="ws-primary"
        workspaces={workspaces}
        disabled
        onMove={() => {}}
        onClose={() => {}}
      />,
    );
    expect(html).toContain('Stop the session before moving it.');
    const disabledMatches = html.match(/disabled=""/g) ?? [];
    expect(disabledMatches).toHaveLength(3);
  });

  it('renders empty state when there are no workspaces', () => {
    const html = renderToStaticMarkup(
      <MoveToWorkspaceMenu
        open
        sessionTitle="Refactor parser"
        currentWorkspaceId={null}
        workspaces={[]}
        onMove={() => {}}
        onClose={() => {}}
      />,
    );
    expect(html).toContain('No workspaces available');
  });
});
