import type { SessionRecord } from '../../api/types';
import type { WorkspaceRecord } from '../../api/workspaces';
import { sessionTitle } from '../../lib/sessionLabels';
import { MoveToWorkspaceMenu } from './MoveToWorkspaceMenu';
import { RemoveProjectDialog } from './RemoveProjectDialog';
import { BulkDeleteSessionsDialog, DeleteSessionDialog } from './SessionDialogs';
import { DeleteWorkspaceDialog, TextPromptDialog } from './SidebarDialogs';
import { ProjectContextMenu, SessionContextMenu, WorkspaceContextMenu } from './SidebarMenus';
import type { SidebarActions, SidebarOverlay } from './sidebarActions';

/** The one open context menu or dialog of the sidebar, if any. */
export function SidebarOverlays({
  overlay,
  actions,
  workspaces,
  selectedSessions,
  onOpen,
  onClose,
}: {
  overlay: SidebarOverlay | null;
  actions: SidebarActions;
  workspaces: readonly WorkspaceRecord[];
  selectedSessions: readonly SessionRecord[];
  onOpen: (overlay: SidebarOverlay) => void;
  onClose: () => void;
}) {
  if (!overlay) return null;
  const menu = { actions, onClose, open: onOpen };
  switch (overlay.kind) {
    case 'session-menu': {
      const siblings = workspaces.filter((w) => w.project_id === overlay.session.project_id);
      const bulk = selectedSessions.some((s) => s.id === overlay.session.id) ? selectedSessions.length : 1;
      return <SessionContextMenu {...menu} at={overlay.at} session={overlay.session} canMove={siblings.length > 1} selectedCount={bulk} />;
    }
    case 'workspace-menu':
      return <WorkspaceContextMenu {...menu} at={overlay.at} workspace={overlay.workspace} />;
    case 'project-menu':
      return <ProjectContextMenu {...menu} at={overlay.at} project={overlay.project} />;
    case 'rename-session':
      return (
        <TextPromptDialog
          title="Rename session"
          label="Title"
          initial={overlay.session.title ?? ''}
          onCancel={onClose}
          onSubmit={(title) => actions.session.rename(overlay.session, title)}
        />
      );
    case 'move-session': {
      const { session } = overlay;
      return (
        <MoveToWorkspaceMenu
          open
          sessionTitle={sessionTitle(session.title)}
          currentWorkspaceId={session.workspace_id ?? null}
          workspaces={workspaces.filter((w) => w.project_id === session.project_id)}
          onMove={(target) => {
            actions.session.move(session.id, target);
            onClose();
          }}
          onClose={onClose}
        />
      );
    }
    case 'delete-session':
      return (
        <DeleteSessionDialog
          session={overlay.session}
          onCancel={onClose}
          onConfirm={() => {
            actions.session.remove(overlay.session);
            onClose();
          }}
        />
      );
    case 'bulk-delete':
      return (
        <BulkDeleteSessionsDialog
          count={selectedSessions.length}
          onCancel={onClose}
          onConfirm={() => {
            for (const s of selectedSessions) actions.session.remove(s);
            onClose();
          }}
        />
      );
    case 'rename-workspace':
      return (
        <TextPromptDialog
          title="Rename workspace"
          label="Display name"
          placeholder={overlay.workspace.name}
          initial={overlay.workspace.display_name ?? ''}
          allowEmpty
          onCancel={onClose}
          onSubmit={(name) => actions.workspace.update(overlay.workspace, { display_name: name || null })}
        />
      );
    case 'note-workspace':
      return (
        <TextPromptDialog
          title="Workspace note"
          label="Note"
          placeholder="One line shown on the card"
          initial={overlay.workspace.note}
          allowEmpty
          onCancel={onClose}
          onSubmit={(note) => actions.workspace.update(overlay.workspace, { note })}
        />
      );
    case 'delete-workspace':
      return <DeleteWorkspaceDialog workspace={overlay.workspace} onCancel={onClose} onConfirm={() => actions.workspace.remove(overlay.workspace)} />;
    case 'remove-project':
      return (
        <RemoveProjectDialog
          project={overlay.project}
          stats={actions.project.stats(overlay.project.id)}
          onCancel={onClose}
          onConfirm={() => actions.project.remove(overlay.project)}
        />
      );
  }
}
