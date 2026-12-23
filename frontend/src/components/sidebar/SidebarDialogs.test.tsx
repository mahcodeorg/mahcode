// @vitest-environment happy-dom
import { act, type ReactNode } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { WorkspaceRecord } from '../../api/workspaces';
import { isDirtyWorkspaceError, type DeleteWorkspaceFailure } from './sidebarActions';
import { DeleteWorkspaceDialog } from './SidebarDialogs';

vi.mock('../ui/Sheet', () => ({
  Sheet: ({
    title,
    children,
    footer,
  }: {
    title: string;
    children: ReactNode;
    footer?: ReactNode;
  }) => (
    <div role="dialog" aria-modal="true" aria-label={title}>
      {children}
      {footer}
    </div>
  ),
}));

const WORKSPACE: WorkspaceRecord = {
  id: 'ws-1',
  project_id: 'proj-1',
  path: '/repo/.worktrees/feature-a',
  kind: 'managed',
  name: 'feature-a',
  display_name: null,
  base_ref: 'main',
  parent_workspace_id: null,
  created_by_session_id: null,
  note: '',
  setup_state: 'ok',
  pinned_at: null,
  archived_at: null,
  sort_order: null,
  last_activity_at: '2026-01-01T00:00:00Z',
  created_at: '2026-01-01T00:00:00Z',
  git: null,
};

let container: HTMLDivElement;
let root: Root;

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
});

afterEach(async () => {
  await act(async () => {
    root.unmount();
  });
  container.remove();
  vi.restoreAllMocks();
});

function findButton(label: string): HTMLButtonElement | undefined {
  return Array.from(container.querySelectorAll('button')).find((b) => b.textContent?.trim() === label);
}

describe('isDirtyWorkspaceError', () => {
  it('detects workspace_dirty code and bare 409 status', () => {
    expect(isDirtyWorkspaceError({ code: 'workspace_dirty', status: 409, message: 'dirty' })).toBe(true);
    expect(isDirtyWorkspaceError({ status: 409, message: 'Conflict' })).toBe(true);
    expect(isDirtyWorkspaceError({ dirty: true, message: 'dirty' })).toBe(true);
  });

  it('does not treat other 409 codes (like session_running) as dirty', () => {
    expect(isDirtyWorkspaceError({ code: 'session_running', status: 409, message: 'session is still running' })).toBe(false);
  });

  it('falls back to message matching for string errors', () => {
    expect(isDirtyWorkspaceError('worktree contains modified or untracked files')).toBe(true);
    expect(isDirtyWorkspaceError('use --force to delete it')).toBe(true);
    expect(isDirtyWorkspaceError('Network error')).toBe(false);
  });
});

describe('DeleteWorkspaceDialog', () => {
  it('calls onConfirm with force: false and closes on success', async () => {
    const onCancel = vi.fn();
    const onConfirm = vi.fn(async (): Promise<DeleteWorkspaceFailure | null> => null);

    await act(async () => {
      root.render(<DeleteWorkspaceDialog workspace={WORKSPACE} onCancel={onCancel} onConfirm={onConfirm} />);
    });

    const deleteButton = findButton('Delete');
    expect(deleteButton).toBeTruthy();

    await act(async () => {
      deleteButton!.click();
    });

    expect(onConfirm).toHaveBeenCalledTimes(1);
    expect(onConfirm).toHaveBeenCalledWith({ force: false });
    expect(onCancel).toHaveBeenCalledTimes(1);
  });

  it('transitions to Force delete on dirty error and retries with force: true', async () => {
    const onCancel = vi.fn();
    const onConfirm = vi
      .fn()
      .mockResolvedValueOnce({
        code: 'workspace_dirty',
        status: 409,
        dirty: true,
        message: 'worktree contains modified or untracked files; use --force',
      })
      .mockResolvedValueOnce(null);

    await act(async () => {
      root.render(<DeleteWorkspaceDialog workspace={WORKSPACE} onCancel={onCancel} onConfirm={onConfirm} />);
    });

    await act(async () => {
      findButton('Delete')!.click();
    });

    expect(onCancel).not.toHaveBeenCalled();
    expect(onConfirm).toHaveBeenNthCalledWith(1, { force: false });

    const alert = container.querySelector('[role="alert"]');
    expect(alert?.textContent).toContain('This worktree has modified or untracked files.');
    expect(alert?.textContent).toContain('permanently discard');
    expect(alert?.textContent).toContain('worktree contains modified or untracked files; use --force');

    const forceButton = findButton('Force delete');
    expect(forceButton).toBeTruthy();
    expect(findButton('Delete')).toBeUndefined();

    await act(async () => {
      forceButton!.click();
    });

    expect(onConfirm).toHaveBeenNthCalledWith(2, { force: true });
    expect(onCancel).toHaveBeenCalledTimes(1);
  });

  it('transitions to Force delete when server returns a dirty string message', async () => {
    const onCancel = vi.fn();
    const onConfirm = vi.fn().mockResolvedValueOnce('fatal: contains modified or untracked files, use --force');

    await act(async () => {
      root.render(<DeleteWorkspaceDialog workspace={WORKSPACE} onCancel={onCancel} onConfirm={onConfirm} />);
    });

    await act(async () => {
      findButton('Delete')!.click();
    });

    expect(findButton('Force delete')).toBeTruthy();
    expect(onCancel).not.toHaveBeenCalled();
  });

  it('keeps normal Delete button on non-dirty errors', async () => {
    const onCancel = vi.fn();
    const onConfirm = vi.fn().mockResolvedValueOnce({
      code: 'session_running',
      status: 409,
      dirty: false,
      message: 'A session is still running in this workspace',
    });

    await act(async () => {
      root.render(<DeleteWorkspaceDialog workspace={WORKSPACE} onCancel={onCancel} onConfirm={onConfirm} />);
    });

    await act(async () => {
      findButton('Delete')!.click();
    });

    expect(onCancel).not.toHaveBeenCalled();
    expect(findButton('Delete')).toBeTruthy();
    expect(findButton('Force delete')).toBeUndefined();
    expect(container.querySelector('[role="alert"]')?.textContent).toContain('A session is still running in this workspace');
  });
});
