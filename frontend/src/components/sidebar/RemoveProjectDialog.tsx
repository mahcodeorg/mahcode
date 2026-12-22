import { Trash2 } from 'lucide-react';
import { useState } from 'react';
import type { ProjectRecord } from '../../api/types';
import { removeProjectMessage, type ProjectSessionStats } from '../../session/projectActions';
import { Button, Spinner } from '../ui/primitives';
import { Sheet } from '../ui/Sheet';

export function RemoveProjectProgress({
  initialSessions,
  currentSessions,
}: {
  initialSessions: number;
  currentSessions: number;
}) {
  const removedSessions = Math.max(0, initialSessions - currentSessions);
  const clampedRemoved = Math.min(removedSessions, initialSessions);
  const progressPercent = initialSessions > 0 ? Math.round((clampedRemoved / initialSessions) * 100) : 0;

  return (
    <div className="mt-4 space-y-2">
      {initialSessions > 0 ? (
        <>
          <div className="flex items-center justify-between text-xs text-muted">
            <span>
              {removedSessions < initialSessions
                ? `Removing sessions (${removedSessions} / ${initialSessions})…`
                : 'Finishing project cleanup…'}
            </span>
            <span className="tabular-nums">{progressPercent}%</span>
          </div>
          <div
            role="progressbar"
            aria-label="Removing project sessions"
            aria-valuemin={0}
            aria-valuemax={initialSessions}
            aria-valuenow={clampedRemoved}
            className="h-2 w-full overflow-hidden rounded-full bg-border/50"
          >
            {removedSessions === 0 ? (
              <div className="h-full w-full animate-pulse rounded-full bg-danger/40" />
            ) : (
              <div
                className="h-full rounded-full bg-danger transition-all duration-300 ease-out"
                style={{ width: `${progressPercent}%` }}
              />
            )}
          </div>
        </>
      ) : (
        <>
          <p className="text-xs text-muted">Removing project…</p>
          <div
            role="progressbar"
            aria-label="Removing project"
            className="h-2 w-full overflow-hidden rounded-full bg-border/50"
          >
            <div className="h-full w-full animate-pulse rounded-full bg-danger/60" />
          </div>
        </>
      )}
    </div>
  );
}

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
  const [initialSessions, setInitialSessions] = useState<number | null>(null);
  const confirm = async () => {
    setInitialSessions(stats.sessions);
    setPending(true);
    const ok = await onConfirm();
    if (ok) {
      onCancel();
    } else {
      setPending(false);
      setInitialSessions(null);
    }
  };

  const handleClose = () => {
    if (!pending) onCancel();
  };

  return (
    <Sheet
      title="Remove project"
      onClose={handleClose}
      footer={
        <div className="flex justify-end gap-2">
          <Button variant="ghost" onClick={handleClose} disabled={pending}>
            Cancel
          </Button>
          <Button variant="danger" onClick={() => void confirm()} disabled={pending} autoFocus>
            {pending ? <Spinner className="h-4 w-4" /> : <Trash2 className="h-4 w-4" />} Remove project
          </Button>
        </div>
      }
    >
      <p className="text-sm">{removeProjectMessage(project, stats)}</p>
      {stats.running > 0 && !pending && (
        <p className="mt-3 rounded-lg border border-warn/30 bg-warn/5 p-3 text-xs text-warn">
          {stats.running === 1 ? 'A session is' : `${stats.running} sessions are`} still running. Stop{' '}
          {stats.running === 1 ? 'it' : 'them'} first; the server refuses to remove a project with busy sessions.
        </p>
      )}
      {pending && (
        <RemoveProjectProgress
          initialSessions={initialSessions ?? stats.sessions}
          currentSessions={stats.sessions}
        />
      )}
    </Sheet>
  );
}
