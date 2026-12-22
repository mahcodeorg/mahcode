// Row / card / header actions the workspace sidebar menus call. The shell
// supplies them (`workspace/useSidebarActions`); when absent the sidebar renders
// without context menus, which keeps the presentational components testable.

import type { PatchProjectRequest, ProjectRecord, SessionRecord } from '../../api/types';
import type { UpdateWorkspaceRequest, WorkspaceRecord } from '../../api/workspaces';
import type { ProjectSessionStats } from '../../session/projectActions';

export interface ProjectOrderChange {
  id: string;
  fields: PatchProjectRequest;
}

export interface SidebarActions {
  session: {
    rename: (session: SessionRecord, title: string) => void;
    togglePin: (session: SessionRecord) => void;
    toggleRead: (session: SessionRecord) => void;
    toggleArchive: (session: SessionRecord) => void;
    remove: (session: SessionRecord) => void;
    copyId: (session: SessionRecord) => void;
    copyResume: (session: SessionRecord) => void;
    move: (sessionId: string, workspaceId: string) => void;
  };
  workspace: {
    open: (workspaceId: string) => void;
    newSession: (workspaceId: string) => void;
    update: (workspace: WorkspaceRecord, patch: UpdateWorkspaceRequest) => void;
    copyPath: (workspace: WorkspaceRecord) => void;
    copyBranch: (workspace: WorkspaceRecord) => void;
    /** Resolves to a server error message, or `null` once deleted. */
    remove: (workspace: WorkspaceRecord) => Promise<string | null>;
  };
  project: {
    newSessionInPrimary: (projectId: string) => void;
    remove: (project: ProjectRecord) => Promise<boolean>;
    stats: (projectId: string) => ProjectSessionStats;
    /** Optimistically apply and persist manual order / nesting changes. */
    reorder: (changes: readonly ProjectOrderChange[]) => void;
  };
}

/** Where a context menu opens: the pointer for right-click, the button corner for "⋯". */
export interface MenuPoint {
  x: number;
  y: number;
}

export type SidebarOverlay =
  | { kind: 'session-menu'; session: SessionRecord; at: MenuPoint }
  | { kind: 'workspace-menu'; workspace: WorkspaceRecord; at: MenuPoint }
  | { kind: 'project-menu'; project: ProjectRecord; at: MenuPoint }
  | { kind: 'rename-session'; session: SessionRecord }
  | { kind: 'move-session'; session: SessionRecord }
  | { kind: 'delete-session'; session: SessionRecord }
  | { kind: 'rename-workspace'; workspace: WorkspaceRecord }
  | { kind: 'note-workspace'; workspace: WorkspaceRecord }
  | { kind: 'delete-workspace'; workspace: WorkspaceRecord }
  | { kind: 'remove-project'; project: ProjectRecord }
  | { kind: 'combine-sessions' }
  | { kind: 'bulk-delete' };

export type OpenMenu = (overlay: SidebarOverlay) => void;
