import { useNow } from '../../../../lib/useNow';
import { useCallback, useEffect, useRef, useState } from 'react';
import { listContextChanges, undoContextChange, type BotContextChange, type BotContextItem } from '../../../../api/botContext';
import { ApiError } from '../../../../api/errors';
import type { ApiClient } from '../../../../api/http';
import { Button, Spinner } from '../../../ui/primitives';
import { ACTION_LABELS, SECTION_LABELS, TRIGGER_LABELS, timeAgo } from './contextText';

export const UNDO_CONFLICT =
  'This item has changed since then, so the change can no longer be undone. Edit the item directly instead.';

function describe(item: BotContextItem): string {
  const flags = [SECTION_LABELS[item.section], item.status, item.pinned ? 'pinned' : null].filter(Boolean);
  return `${item.text} (${flags.join(', ')})`;
}

function Side({ label, item }: { label: string; item: BotContextItem | null }) {
  if (!item) return null;
  return (
    <p className="break-words text-xs">
      <span className="text-faint">{label}: </span>
      <span className="whitespace-pre-wrap text-muted">{describe(item)}</span>
    </p>
  );
}

/** Change history with Undo. Re-read whenever `revision` moves. */
export function ContextHistory({
  api,
  botId,
  revision,
  onUndone,
}: {
  api: ApiClient;
  botId: string;
  revision: number;
  onUndone: () => void;
}) {
  const now = useNow();
  const [changes, setChanges] = useState<BotContextChange[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [undoError, setUndoError] = useState<{ id: string; message: string } | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const seqRef = useRef(0);

  const load = useCallback(() => {
    const seq = ++seqRef.current;
    listContextChanges(api.workspaceClient(), botId).then(
      (next) => {
        if (seq !== seqRef.current) return;
        setChanges(next);
        setError(null);
      },
      (err: Error) => {
        if (seq === seqRef.current) setError(err.message || 'Could not load history');
      },
    );
  }, [api, botId]);

  useEffect(load, [load, revision]);

  const undo = async (change: BotContextChange) => {
    setBusyId(change.id);
    setUndoError(null);
    try {
      await undoContextChange(api.workspaceClient(), botId, change.id);
      onUndone();
    } catch (err) {
      const conflict = err instanceof ApiError && err.status === 409;
      setUndoError({ id: change.id, message: conflict ? UNDO_CONFLICT : (err as Error).message || 'Could not undo' });
      load();
    } finally {
      setBusyId(null);
    }
  };

  return (
    <div className="space-y-2">
      {error ? (
        <div role="alert" className="flex items-center justify-between gap-2 text-xs text-danger">
          <span>{error}</span>
          <Button onClick={load}>Retry</Button>
        </div>
      ) : null}
      {!changes && !error ? (
        <p className="flex items-center gap-2 text-sm text-muted">
          <Spinner /> Loading history…
        </p>
      ) : null}
      {changes?.length === 0 ? <p className="text-sm text-muted">No changes yet.</p> : null}
      <ul className="space-y-2">
        {changes?.map((change) => (
          <li key={change.id} className="space-y-1 rounded-lg bg-fg/[0.025] p-2.5 ring-1 ring-fg/[0.06]">
            <div className="flex items-start justify-between gap-2">
              <p className="min-w-0 text-xs text-fg">
                <span className="font-medium">{ACTION_LABELS[change.action] ?? change.action}</span>
                <span className="text-faint">
                  {` by ${change.actor === 'user' ? 'you' : 'the bot'} · ${TRIGGER_LABELS[change.trigger] ?? change.trigger} · ${timeAgo(change.created_at, now)}`}
                </span>
              </p>
              {change.undone ? (
                <span className="shrink-0 text-xs text-faint">Undone</span>
              ) : change.action !== 'undo' ? (
                <Button
                  className="min-h-[36px] shrink-0 px-2.5 text-xs"
                  disabled={busyId !== null}
                  onClick={() => void undo(change)}
                >
                  Undo
                </Button>
              ) : null}
            </div>
            <Side label="Before" item={change.before} />
            <Side label="After" item={change.after} />
            {change.quote ? (
              <blockquote className="whitespace-pre-wrap break-words border-l-2 border-border pl-2 text-xs text-faint">
                {change.quote}
              </blockquote>
            ) : null}
            {undoError?.id === change.id ? (
              <p role="alert" className="text-xs text-danger">
                {undoError.message}
              </p>
            ) : null}
          </li>
        ))}
      </ul>
    </div>
  );
}
