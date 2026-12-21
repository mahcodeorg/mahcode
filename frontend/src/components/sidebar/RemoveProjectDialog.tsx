import { Trash2 } from 'lucide-react';
import { useState } from 'react';
import type { ProjectRecord } from '../../../api/types';
import { removeProjectMessage, type ProjectSessionStats } from '../../../session/projectActions';
import { Button, Spinner } from '../../ui/primitives';
import { Sheet } from '../../ui/Sheet';

export function RemoveProjectDialog({
  project,
  stats,
  onCancel,
  onConfirm,
}: {
  project: ProjectRecord;
  stats: ProjectSessionStats;
  onCancel: () => void;
  /** Resolves true when the project was removed (the dialog then closes). */
  onConfirm: () => Promise<boolean>;
}) {
  const [pending, setPending] = useState(false);
  const confirm = async () => {
    setPending(true);
    const ok = await onConfirm();
    if (ok) onCancel();
    else setPending(false);
  };

  return (
    <Sheet
      title="Remove project"
      onClose={onCancel}
      footer={
        <div className="flex justify-end gap-2">
          <Button variant="ghost" onClick={onCancel} disabled={pending}>
            Cancel
          </Button>
          <Button variant="danger" onClick={() => void confirm()} disabled={pending} autoFocus>
            {pending ? <Spinner className="h-4 w-4" /> : <Trash2 className="h-4 w-4" />} Remove project
          </Button>
        </div>
      }
    >
      <p className="text-sm">{removeProjectMessage(project, stats)}</p>
      {stats.running > 0 && (
        <p className="mt-3 rounded-lg border border-warn/30 bg-warn/5 p-3 text-xs text-warn">
          {stats.running === 1 ? 'A session is' : `${stats.running} sessions are`} still running. Stop{' '}
          {stats.running === 1 ? 'it' : 'them'} first; the server refuses to remove a project with busy sessions.
        </p>
      )}
    </Sheet>
  );
}
