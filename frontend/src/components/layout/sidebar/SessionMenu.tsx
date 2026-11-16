import { Archive, ArchiveRestore, Circle, CircleDot, Copy, Pencil, Pin, PinOff, Terminal, Trash2 } from 'lucide-react';
import type { RefObject } from 'react';
import type { SessionRecord } from '../../../api/types';
import { sessionTitle } from '../../../lib/sessionLabels';
import { Button } from '../../ui/primitives';
import { Menu, MenuItem, MenuSeparator } from '../../ui/Menu';
import { Sheet } from '../../ui/Sheet';
import type { RowHandlers } from './rowHandlers';

export function SessionMenu({
  session,
  anchorRef,
  unread,
  selectedCount,
  handlers,
  onClose,
  onRename,
  onDelete,
}: {
  session: SessionRecord;
  anchorRef: RefObject<HTMLElement>;
  unread: boolean;
  selectedCount?: number;
  handlers: RowHandlers;
  onClose: () => void;
  onRename: () => void;
  onDelete: () => void;
}) {
  // Run the action after closing so focus returns to the anchor first.
  const run = (action: () => void, refocus = true) => () => {
    onClose();
    if (refocus) anchorRef.current?.focus();
    action();
  };
  const pinned = !!session.pinned_at;
  const archived = !!session.archived_at;

  return (
    <Menu anchorRef={anchorRef} onClose={onClose} label={`Actions for ${sessionTitle(session.title)}`}>
      <MenuItem icon={<Pencil className="h-4 w-4" />} onSelect={run(onRename, false)}>
        Rename
      </MenuItem>
      <MenuItem icon={pinned ? <PinOff className="h-4 w-4" /> : <Pin className="h-4 w-4" />} onSelect={run(() => handlers.togglePin(session))}>
        {pinned ? 'Unpin' : 'Pin'}
      </MenuItem>
      <MenuItem
        icon={unread ? <Circle className="h-4 w-4" /> : <CircleDot className="h-4 w-4" />}
        onSelect={run(() => (unread ? handlers.markRead(session) : handlers.markUnread(session)))}
      >
        {unread ? 'Mark as read' : 'Mark as unread'}
      </MenuItem>
      <MenuSeparator />
      <MenuItem icon={<Copy className="h-4 w-4" />} onSelect={run(() => handlers.copyId(session))}>
        Copy session ID
      </MenuItem>
      <MenuItem icon={<Terminal className="h-4 w-4" />} onSelect={run(() => handlers.copyResume(session))}>
        Copy resume command
      </MenuItem>
      <MenuSeparator />
      <MenuItem
        icon={archived ? <ArchiveRestore className="h-4 w-4" /> : <Archive className="h-4 w-4" />}
        onSelect={run(() => handlers.toggleArchive(session))}
      >
        {archived ? 'Unarchive' : 'Archive'}
      </MenuItem>
      <MenuItem danger icon={<Trash2 className="h-4 w-4" />} onSelect={run(onDelete, false)}>
        {selectedCount && selectedCount > 1 ? `Delete ${selectedCount} sessions` : 'Delete'}
      </MenuItem>
    </Menu>
  );
}

export function DeleteSessionDialog({ session, onCancel, onConfirm }: { session: SessionRecord; onCancel: () => void; onConfirm: () => void }) {
  return (
    <Sheet
      title="Delete session"
      onClose={onCancel}
      footer={
        <div className="flex justify-end gap-2">
          <Button variant="ghost" onClick={onCancel}>
            Cancel
          </Button>
          <Button variant="danger" onClick={onConfirm} autoFocus>
            <Trash2 className="h-4 w-4" /> Delete
          </Button>
        </div>
      }
    >
      <p className="text-sm">
        Delete <span className="font-medium">&lsquo;{sessionTitle(session.title)}&rsquo;</span>? This permanently removes the session and its
        subagent history.
      </p>
    </Sheet>
  );
}

export function BulkDeleteSessionsDialog({
  count,
  onCancel,
  onConfirm,
}: {
  count: number;
  onCancel: () => void;
  onConfirm: () => void;
}) {
  return (
    <Sheet
      title={`Delete ${count} ${count === 1 ? 'session' : 'sessions'}`}
      onClose={onCancel}
      footer={
        <div className="flex justify-end gap-2">
          <Button variant="ghost" onClick={onCancel}>
            Cancel
          </Button>
          <Button variant="danger" onClick={onConfirm} autoFocus>
            <Trash2 className="h-4 w-4" /> Delete {count}
          </Button>
        </div>
      }
    >
      <p className="text-sm">
        Permanently delete <span className="font-medium">{count}</span> selected {count === 1 ? 'session' : 'sessions'} and their subagent history?
      </p>
    </Sheet>
  );
}
