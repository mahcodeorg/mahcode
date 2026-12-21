import { describe, expect, it, vi } from 'vitest';
import type { ProjectRecord, SessionRecord } from '../../api/types';
import type { WorkspaceRecord } from '../../api/workspaces';
import { buildPaletteItems, type PaletteHostData } from './buildPaletteItems';

const project = (id: string, name: string): ProjectRecord => ({ id, path: `/repo/${name}`, name, created_at: '2026-01-01T00:00:00Z' });
const workspace = (id: string, projectId: string, extra: Partial<WorkspaceRecord> = {}): WorkspaceRecord =>
  ({
    id,
    project_id: projectId,
    path: '/x',
    kind: 'primary',
    name: id,
    display_name: null,
    base_ref: null,
    parent_workspace_id: null,
    created_by_session_id: null,
    note: '',
    setup_state: 'ok',
    pinned_at: null,
    archived_at: null,
    sort_order: null,
    last_activity_at: '2026-01-01T10:00:00Z',
    created_at: '2026-01-01T00:00:00Z',
    git: null,
    ...extra,
  }) as WorkspaceRecord;
const session = (id: string, projectId: string, workspaceId: string, extra: Partial<SessionRecord> = {}): SessionRecord =>
  ({
    id,
    project_id: projectId,
    workspace_id: workspaceId,
    parent_session_id: null,
    agent: 'coder',
    title: `Session ${id}`,
    status: 'idle',
    created_at: '2026-01-01T00:00:00Z',
    updated_at: '2026-01-01T10:00:00Z',
    ...extra,
  }) as SessionRecord;

const remote: PaletteHostData = {
  id: 'h2',
  label: 'Build box',
  projects: [project('rp', 'remote-proj')],
  workspaces: [workspace('rw', 'rp', { display_name: 'Remote WS' })],
  sessions: [session('rs', 'rp', 'rw'), session('child', 'rp', 'rw', { parent_session_id: 'rs' })],
};

function build() {
  const handlers = {
    onSelectWorkspace: vi.fn(),
    onSelectSession: vi.fn(),
    onSelectProject: vi.fn(),
    onSelectHostWorkspace: vi.fn(),
    onSelectHostSession: vi.fn(),
    onSwitchHost: vi.fn(),
  };
  const items = buildPaletteItems({
    projects: [project('p1', 'local-proj')],
    workspaces: [workspace('w1', 'p1')],
    sessions: [session('s1', 'p1', 'w1')],
    activeHostLabel: 'Laptop',
    otherHosts: [remote, { id: 'h3', label: 'Idle host', projects: [], workspaces: [], sessions: [] }],
    ...handlers,
  });
  return { items, handlers };
}

describe('buildPaletteItems across hosts (P8-U2)', () => {
  it('lists other hosts with host-labelled details and skips child sessions', () => {
    const { items } = build();
    const ws = items.find((i) => i.id === 'host:h2:workspace:rw');
    expect(ws?.label).toBe('Remote WS');
    expect(ws?.detail).toBe('Build box · remote-proj');
    expect(items.some((i) => i.id === 'host:h2:session:child')).toBe(false);
    expect(items.find((i) => i.id === 'host:h2:session:rs')?.detail).toBe('Build box · Remote WS');
    expect(items.find((i) => i.id === 'host:h2:project:rp')?.section).toBe('projects');
  });

  it('labels active-host items with the active host name when there are two or more hosts', () => {
    const { items } = build();
    expect(items.find((i) => i.id === 'workspace:w1')?.detail).toBe('Laptop · local-proj');
  });

  it('keeps single-host details unlabelled', () => {
    const items = buildPaletteItems({
      projects: [project('p1', 'local-proj')],
      workspaces: [workspace('w1', 'p1')],
      sessions: [],
      activeHostLabel: 'Laptop',
      onSelectWorkspace: vi.fn(),
      onSelectSession: vi.fn(),
    });
    expect(items[0]?.detail).toBe('local-proj');
  });

  it('opens other-host items through the host navigation handlers, ignoring split', () => {
    const { items, handlers } = build();
    items.find((i) => i.id === 'host:h2:session:rs')?.onSelect(true);
    expect(handlers.onSelectHostSession).toHaveBeenCalledWith('h2', 'rw', 'rs');
    items.find((i) => i.id === 'host:h2:workspace:rw')?.onSelect(false);
    expect(handlers.onSelectHostWorkspace).toHaveBeenCalledWith('h2', 'rw');
    items.find((i) => i.id === 'host:h2:project:rp')?.onSelect(false);
    expect(handlers.onSelectHostWorkspace).toHaveBeenLastCalledWith('h2', 'rw');
    expect(handlers.onSelectWorkspace).not.toHaveBeenCalled();
  });

  it('adds a Switch to <host> action per other host', () => {
    const { items, handlers } = build();
    const switches = items.filter((i) => i.id.startsWith('action:switch-host:'));
    expect(switches.map((i) => i.label)).toEqual(['Switch to Build box', 'Switch to Idle host']);
    expect(switches.every((i) => i.section === 'actions')).toBe(true);
    switches[1]?.onSelect(false);
    expect(handlers.onSwitchHost).toHaveBeenCalledWith('h3');
  });
});
