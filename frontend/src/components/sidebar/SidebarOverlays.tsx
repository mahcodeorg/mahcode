import { useState } from 'react';
import type { StartCombineRequest } from '../../api/combine';
import type { SessionRecord } from '../../api/types';
import type { WorkspaceRecord } from '../../api/workspaces';
import { sessionTitle } from '../../lib/sessionLabels';
import { checkCombineEligibility } from '../../workspace/combineEligibility';
import { CombineSessionsModal } from '../session/CombineSessionsModal';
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
  allSessions,
  botSessionIds,
  lockedSessionIds,
  onCombineSessions,
  onOpen,
  onClose,
  workspaceMoves,
}: {
  overlay: SidebarOverlay | null;
  actions: SidebarActions;
  workspaces: readonly WorkspaceRecord[];
  selectedSessions: readonly SessionRecord[];
  allSessions?: readonly SessionRecord[];
  botSessionIds?: ReadonlySet<string>;
  lockedSessionIds?: ReadonlySet<string>;
  onCombineSessions?: (req: StartCombineRequest) => Promise<unknown>;
  onOpen: (overlay: SidebarOverlay) => void;
  /** Move up / down for a workspace; absent unless the sort is manual. */
  workspaceMoves?: (workspaceId: string) => { onUp?: () => void; onDown?: () => void } | undefined;
  onClose: () => void;
}) {
  const [combinePending, setCombinePending] = useState(false);
  const [combineError, setCombineError] = useState<string | null>(null);
  if (!overlay) return null;
  const menu = { actions, onClose, open: onOpen };
  switch (overlay.kind) {
    case 'session-menu': {
      const siblings = workspaces.filter((w) => w.project_id === overlay.session.project_id);
      const inSelection = selectedSessions.some((s) => s.id === overlay.session.id);
      const bulk = inSelection ? selectedSessions.length : 1;
      const combineEligibility =
        bulk >= 2 && onCombineSessions
          ? checkCombineEligibility(
              selectedSessions.map((s) => s.id),
              allSessions ?? selectedSessions,
              botSessionIds,
              lockedSessionIds,
            )
          : undefined;
      return (
        <SessionContextMenu
          {...menu}
          at={overlay.at}
          session={overlay.session}
          canMove={siblings.length > 1}
          selectedCount={bulk}
          combineEligibility={combineEligibility}
        />
      );
    }
    case 'workspace-menu':
      return (
        <WorkspaceContextMenu
          {...menu}
          at={overlay.at}
          workspace={overlay.workspace}
          moves={workspaceMoves?.(overlay.workspace.id)}
        />
      );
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
    case 'combine-sessions':
      return (
        <CombineSessionsModal
          open
          sessions={selectedSessions}
          workspaces={workspaces}
          pending={combinePending}
          error={combineError}
          onCancel={() => {
            if (combinePending) return;
            setCombineError(null);
            onClose();
          }}
          onConfirm={async (opts) => {
            if (!onCombineSessions) return;
            setCombinePending(true);
            setCombineError(null);
            try {
              await onCombineSessions({
                session_ids: selectedSessions.map((s) => s.id),
                delete_sources: opts.delete_sources,
                save_memory: opts.save_memory,
                title: opts.title,
              });
              onClose();
            } catch (err) {
              setCombineError((err as Error).message || 'Could not start combine job');
            } finally {
              setCombinePending(false);
            }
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
      return (
        <DeleteWorkspaceDialog
          workspace={overlay.workspace}
          onCancel={onClose}
          onConfirm={(options) => actions.workspace.remove(overlay.workspace, options)}
        />
      );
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
