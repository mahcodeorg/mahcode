import { useRef, useState } from 'react';
import { undoContextChange, type BotContextChange } from '../../../../api/botContext';
import { ApiError } from '../../../../api/errors';
import type { ApiClient } from '../../../../api/http';
import { useNow } from '../../../../lib/useNow';
import { Button, Spinner } from '../../../ui/primitives';
import { ContextChangeEntry } from './ContextChangeEntry';
import { useContextChanges } from './useContextChanges';
import { useScrollHold } from './useScrollHold';

export const UNDO_CONFLICT =
  'This item has changed since then, so the change can no longer be undone. Edit the item directly instead.';

interface Props {
  api: ApiClient;
  botId: string;
  revision: number;
  onUndone: () => void;
}

/** Change history with Undo. Re-read whenever `revision` moves. */
export function ContextHistory(props: Props) {
  // Nothing loaded or in flight for one bot may show up under another.
  return <History key={props.botId} {...props} />;
}

function History({ api, botId, revision, onUndone }: Props) {
  const now = useNow();
  const listRef = useRef<HTMLUListElement>(null);
  const hold = useScrollHold(listRef);
  const { changes, cursor, error, olderError, loadingOlder, load, loadOlder } = useContextChanges(
    api,
    botId,
    revision,
    hold,
  );
  const [undoError, setUndoError] = useState<{ id: string; message: string } | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);

  const undo = async (change: BotContextChange) => {
    setBusyId(change.id);
    setUndoError(null);
    try {
      await undoContextChange(api.workspaceClient(), botId, change.id);
      onUndone();
    } catch (err) {
      const conflict = err instanceof ApiError && err.status === 409;
      setUndoError({ id: change.id, message: conflict ? UNDO_CONFLICT : (err as Error).message || 'Could not undo' });
    } finally {
      load();
      setBusyId(null);
    }
  };

  return (
    <div className="space-y-2">
      {error ? (
        <div role="alert" className="flex items-center justify-between gap-2 text-xs text-danger">
          <span>{error}</span>
          <Button className="min-h-[44px]" onClick={load}>
            Retry
          </Button>
        </div>
      ) : null}
      {!changes && !error ? (
        <p className="flex items-center gap-2 text-sm text-muted">
          <Spinner /> Loading history…
        </p>
      ) : null}
      {changes?.length === 0 ? <p className="text-sm text-muted">No changes yet.</p> : null}
      <ul ref={listRef} className="space-y-2">
        {changes?.map((change) => (
          <ContextChangeEntry
            key={change.id}
            change={change}
            now={now}
            busy={busyId !== null}
            error={undoError?.id === change.id ? undoError.message : null}
            onUndo={() => void undo(change)}
          />
        ))}
      </ul>
      {olderError ? (
        <div role="alert" className="flex items-center justify-between gap-2 text-xs text-danger">
          <span>{olderError}</span>
          <Button className="min-h-[44px]" onClick={loadOlder}>
            Retry
          </Button>
        </div>
      ) : cursor ? (
        <Button className="min-h-[44px] w-full" disabled={loadingOlder} onClick={loadOlder}>
          {loadingOlder ? (
            <>
              <Spinner className="h-3.5 w-3.5" /> Loading older changes…
            </>
          ) : (
            'Show older'
          )}
        </Button>
      ) : cursor === null && changes?.length ? (
        <p className="py-2 text-center text-xs text-faint">No older changes.</p>
      ) : null}
    </div>
  );
}
