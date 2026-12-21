import { describe, expect, it } from 'vitest';
import type { WorkspaceRecord } from '../api/workspaces';
import {
  draftBesideSession,
  draftComposerKey,
  draftInProject,
  draftInWorkspace,
  draftNavigation,
  draftLabel,
  primaryWorkspace,
  sameDraft,
  type NavSnapshot,
} from './draftSession';

const ws = (id: string, project_id: string, kind: string, name = id) =>
  ({ id, project_id, kind, name, display_name: '' }) as unknown as WorkspaceRecord;
const list = [ws('w2', 'p1', 'managed'), ws('w1', 'p1', 'primary', 'main'), ws('w3', 'p2', 'managed')];

describe('draft targets', () => {
  it('prefers the primary workspace of a project', () => {
    expect(primaryWorkspace(list, 'p1')?.id).toBe('w1');
    expect(primaryWorkspace(list, 'p2')?.id).toBe('w3');
    expect(primaryWorkspace(list, 'none')).toBeNull();
  });
  it('resolves workspace and project drafts', () => {
    expect(draftInWorkspace(list, 'w3')).toEqual({ workspaceId: 'w3', projectId: 'p2' });
    expect(draftInProject(list, 'p1')).toEqual({ workspaceId: 'w1', projectId: 'p1' });
    expect(draftInProject(list, 'fresh')).toEqual({ workspaceId: null, projectId: 'fresh' });
  });
  it('opens beside a session in its workspace, else its project', () => {
    expect(draftBesideSession(list, { workspace_id: 'w2', project_id: 'p1' })).toEqual({ workspaceId: 'w2', projectId: 'p1' });
    expect(draftBesideSession(list, { workspace_id: null, project_id: 'p2' })).toEqual({ workspaceId: 'w3', projectId: 'p2' });
    expect(draftBesideSession(list, { workspace_id: null, project_id: '' })).toBeNull();
  });
  it('compares drafts and keys the composer text per target', () => {
    expect(sameDraft(null, null)).toBe(true);
    expect(sameDraft({ workspaceId: 'a', projectId: 'p' }, null)).toBe(false);
    expect(sameDraft({ workspaceId: 'a', projectId: 'p' }, { workspaceId: 'a', projectId: 'p' })).toBe(true);
    expect(draftComposerKey('s', { workspaceId: 'w1', projectId: 'p1' })).toBe('mahcode.draft.s.new.w1');
    expect(draftComposerKey('s', { workspaceId: null, projectId: 'p1' })).toBe('mahcode.draft.s.new.p1');
  });
  it('labels with the workspace name, else the project name', () => {
    const projects = [{ id: 'p9', name: 'Proj' }] as never;
    expect(draftLabel({ workspaceId: 'w1', projectId: 'p1' }, list, projects)).toBe('main');
    expect(draftLabel({ workspaceId: null, projectId: 'p9' }, list, projects)).toBe('Proj');
  });
});

describe('draftNavigation', () => {
  const base: NavSnapshot = { activeId: 'a', focused: 'a', layoutWorkspaceId: 'w1', autoRoute: false };
  it('keeps an unchanged state', () => {
    expect(draftNavigation(base, { ...base })).toBe('keep');
  });
  it('discards when the user picks another tab or session', () => {
    expect(draftNavigation(base, { ...base, focused: 'b' })).toBe('discard');
    expect(draftNavigation(base, { ...base, activeId: 'b', focused: 'b' })).toBe('discard');
  });
  it('discards when automations open', () => {
    expect(draftNavigation(base, { ...base, autoRoute: true })).toBe('discard');
  });
  it('rebases while the layout settles after a workspace switch', () => {
    expect(draftNavigation(base, { ...base, layoutWorkspaceId: 'w2', focused: null })).toBe('rebase');
    const switched: NavSnapshot = { activeId: 'a', focused: null, layoutWorkspaceId: 'w2', autoRoute: false };
    expect(draftNavigation(switched, { ...switched, focused: 'x' })).toBe('rebase');
  });
  it('rebases when the route is pulled to the focused tab', () => {
    const empty: NavSnapshot = { activeId: null, focused: 'x', layoutWorkspaceId: 'w1', autoRoute: false };
    expect(draftNavigation(empty, { ...empty, activeId: 'x' })).toBe('rebase');
    expect(draftNavigation(empty, { ...empty, activeId: 'y' })).toBe('discard');
  });
});
