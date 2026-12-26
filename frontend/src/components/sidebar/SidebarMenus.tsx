import {
  Archive,
  ArchiveRestore,
  Circle,
  CircleDot,
  Copy,
  ExternalLink,
  FolderInput,
  GitBranch,
  GitFork,
  Merge,
  Pencil,
  Pin,
  PinOff,
  SquarePen,
  StickyNote,
  Terminal,
  Trash2,
} from 'lucide-react';
import type { ReactNode } from 'react';
import type { ProjectRecord, SessionRecord } from '../../api/types';
import type { WorkspaceRecord } from '../../api/workspaces';
import { sessionTitle } from '../../lib/sessionLabels';
import { MenuItem, MenuSeparator } from '../ui/Menu';
import { PointMenu } from './PointMenu';
import { ReorderItems } from './ReorderMenu';
import type { MenuPoint, SidebarActions, SidebarOverlay } from './sidebarActions';

const ICON = 'h-4 w-4';

interface MenuProps {
  actions: SidebarActions;
  at: MenuPoint;
  onClose: () => void;
  /** Open a follow-up dialog (rename, confirm, ...). */
  open: (overlay: SidebarOverlay) => void;
}

/** Close the menu, then run the action. */
function runner(onClose: () => void) {
  return (action: () => void) => () => {
    onClose();
    action();
  };
}

export function SessionContextMenu({
  session,
  canMove,
  selectedCount,
  combineEligibility,
  ...p
}: MenuProps & {
  session: SessionRecord;
  canMove: boolean;
  selectedCount: number;
  combineEligibility?: { ok: true } | { ok: false; reason: string };
}) {
  const run = runner(p.onClose);
  const { session: a } = p.actions;
  const pinned = !!session.pinned_at;
  const archived = !!session.archived_at;
  const bulk = selectedCount > 1;
  return (
    <PointMenu at={p.at} onClose={p.onClose} label={`Actions for ${sessionTitle(session.title)}`}>
      <MenuItem icon={<Pencil className={ICON} />} onSelect={run(() => p.open({ kind: 'rename-session', session }))}>
        Rename
      </MenuItem>
      <MenuItem icon={<GitFork className={ICON} />} onSelect={run(() => a.fork(session))}>
        Fork session
      </MenuItem>
      <MenuItem icon={pinned ? <PinOff className={ICON} /> : <Pin className={ICON} />} onSelect={run(() => a.togglePin(session))}>
        {pinned ? 'Unpin' : 'Pin'}
      </MenuItem>
      <MenuItem icon={session.unread ? <Circle className={ICON} /> : <CircleDot className={ICON} />} onSelect={run(() => a.toggleRead(session))}>
        {session.unread ? 'Mark as read' : 'Mark as unread'}
      </MenuItem>
      {canMove ? (
        <MenuItem icon={<FolderInput className={ICON} />} onSelect={run(() => p.open({ kind: 'move-session', session }))}>
          Move to workspace…
        </MenuItem>
      ) : null}
      <MenuSeparator />
      <MenuItem icon={<Copy className={ICON} />} onSelect={run(() => a.copyName(session))}>
        Copy session name
      </MenuItem>
      <MenuItem icon={<Copy className={ICON} />} onSelect={run(() => a.copyId(session))}>
        Copy session ID
      </MenuItem>
      <MenuItem icon={<Terminal className={ICON} />} onSelect={run(() => a.copyResume(session))}>
        Copy resume command
      </MenuItem>
      <MenuSeparator />
      {bulk && combineEligibility ? (
        <MenuItem
          icon={<Merge className={ICON} />}
          disabled={!combineEligibility.ok}
          title={combineEligibility.ok ? `Combine ${selectedCount} sessions` : combineEligibility.reason}
          onSelect={run(() => p.open({ kind: 'combine-sessions' }))}
        >
          Combine sessions…
        </MenuItem>
      ) : null}
      <MenuItem icon={archived ? <ArchiveRestore className={ICON} /> : <Archive className={ICON} />} onSelect={run(() => a.toggleArchive(session))}>
        {archived ? 'Unarchive' : 'Archive'}
      </MenuItem>
      <MenuItem
        danger
        icon={<Trash2 className={ICON} />}
        onSelect={run(() => p.open(bulk ? { kind: 'bulk-delete' } : { kind: 'delete-session', session }))}
      >
        {bulk ? `Delete ${selectedCount} sessions` : 'Delete'}
      </MenuItem>
    </PointMenu>
  );
}

export function WorkspaceContextMenu({
  workspace,
  moves,
  ...p
}: MenuProps & { workspace: WorkspaceRecord; moves?: { onUp?: () => void; onDown?: () => void } }) {
  const run = runner(p.onClose);
  const { workspace: a } = p.actions;
  const pinned = !!workspace.pinned_at;
  const archived = !!workspace.archived_at;
  const label = workspace.display_name || workspace.name;
  return (
    <PointMenu at={p.at} onClose={p.onClose} label={`Actions for ${label}`}>
      <MenuItem icon={<ExternalLink className={ICON} />} onSelect={run(() => a.open(workspace.id))}>
        Open
      </MenuItem>
      <MenuItem icon={<SquarePen className={ICON} />} onSelect={run(() => a.newSession(workspace.id))}>
        New session here
      </MenuItem>
      <MenuSeparator />
      <MenuItem icon={<Pencil className={ICON} />} onSelect={run(() => p.open({ kind: 'rename-workspace', workspace }))}>
        Rename
      </MenuItem>
      <MenuItem icon={<StickyNote className={ICON} />} onSelect={run(() => p.open({ kind: 'note-workspace', workspace }))}>
        Edit note…
      </MenuItem>
      <MenuItem icon={pinned ? <PinOff className={ICON} /> : <Pin className={ICON} />} onSelect={run(() => a.update(workspace, { pinned: !pinned }))}>
        {pinned ? 'Unpin' : 'Pin'}
      </MenuItem>
      {moves ? (
        <>
          <MenuSeparator />
          <ReorderItems {...moves} />
        </>
      ) : null}
      <MenuSeparator />
      <MenuItem icon={<Copy className={ICON} />} onSelect={run(() => a.copyPath(workspace))}>
        Copy path
      </MenuItem>
      {workspace.git?.branch ? (
        <MenuItem icon={<GitBranch className={ICON} />} onSelect={run(() => a.copyBranch(workspace))}>
          Copy branch
        </MenuItem>
      ) : null}
      <MenuSeparator />
      <MenuItem
        icon={archived ? <ArchiveRestore className={ICON} /> : <Archive className={ICON} />}
        onSelect={run(() => a.update(workspace, { archived: !archived }))}
      >
        {archived ? 'Unarchive' : 'Archive'}
      </MenuItem>
      {workspace.kind === 'managed' ? (
        <MenuItem danger icon={<Trash2 className={ICON} />} onSelect={run(() => p.open({ kind: 'delete-workspace', workspace }))}>
          Delete…
        </MenuItem>
      ) : null}
    </PointMenu>
  );
}

export function ProjectContextMenu({ project, ...p }: MenuProps & { project: ProjectRecord }): ReactNode {
  const run = runner(p.onClose);
  return (
    <PointMenu at={p.at} onClose={p.onClose} label={`${project.name} actions`}>
      <MenuItem icon={<SquarePen className={ICON} />} onSelect={run(() => p.actions.project.newSessionInPrimary(project.id))}>
        New session in primary workspace
      </MenuItem>
      <MenuSeparator />
      <MenuItem danger icon={<Trash2 className={ICON} />} onSelect={run(() => p.open({ kind: 'remove-project', project }))}>
        Remove project
      </MenuItem>
    </PointMenu>
  );
}
