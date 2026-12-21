import { Trash2 } from 'lucide-react';
import type { SessionRecord } from '../../api/types';
import { sessionTitle } from '../../lib/sessionLabels';
import { Button } from '../ui/primitives';
import { Sheet } from '../ui/Sheet';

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
