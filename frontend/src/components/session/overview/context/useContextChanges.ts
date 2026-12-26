// The change log of one bot, read a page at a time and re-read in place.

import { useCallback, useEffect, useRef, useState } from 'react';
import { listContextChanges, type BotContextChange, type BotContextChangePage } from '../../../../api/botContext';
import type { ApiClient } from '../../../../api/http';

export const HISTORY_PAGE = 20;
/** The most the daemon returns at once. */
const MAX_PAGE = 500;
/** What is asked of a daemon that cannot page. */
const UNPAGED_LIMIT = 50;

interface Log {
  changes: BotContextChange[] | null;
  /** `before` of the next older page; null at the end, undefined when the daemon cannot page. */
  cursor: string | null | undefined;
}

/**
 * For one `botId` per mounted component. `beforeReplace` runs right before a
 * re-read list is applied, so the view can hold its place.
 */
export function useContextChanges(api: ApiClient, botId: string, revision: number, beforeReplace: () => void) {
  const [log, setLog] = useState<Log>({ changes: null, cursor: null });
  const [error, setError] = useState<string | null>(null);
  const [olderError, setOlderError] = useState<string | null>(null);
  const [loadingOlder, setLoadingOlder] = useState(false);
  const logRef = useRef(log);
  const seqRef = useRef(0);
  const refreshingRef = useRef(false);
  const olderRef = useRef(false);
  const mountRef = useRef(0);

  const apply = useCallback((next: Log) => {
    logRef.current = next;
    setLog(next);
  }, []);

  /** Reads from the top down to the oldest entry already shown. */
  const load = useCallback(() => {
    const seq = ++seqRef.current;
    refreshingRef.current = true;
    const shown = logRef.current.changes;
    const tail = shown?.[shown.length - 1]?.id;
    const read = (limit: number, before?: string): Promise<BotContextChangePage> =>
      listContextChanges(api.workspaceClient(), botId, { limit, before });

    const run = async (): Promise<Log | null> => {
      const limit = tail ? Math.min(MAX_PAGE, (shown?.length ?? 0) + HISTORY_PAGE) : HISTORY_PAGE;
      let page = await read(limit);
      if (page.next_cursor === undefined && limit < UNPAGED_LIMIT) page = await read(UNPAGED_LIMIT);
      let changes = page.changes;
      let cursor = page.next_cursor;
      while (tail && cursor && !changes.some((c) => c.id === tail)) {
        if (seq !== seqRef.current) return null;
        const older = await read(MAX_PAGE, cursor);
        changes = [...changes, ...older.changes];
        cursor = older.next_cursor;
      }
      const end = changes.findIndex((c) => c.id === tail);
      if (cursor !== undefined && end >= 0 && end < changes.length - 1) {
        changes = changes.slice(0, end + 1);
        cursor = tail;
      }
      return { changes, cursor };
    };

    run().then(
      (next) => {
        if (!next || seq !== seqRef.current) return;
        refreshingRef.current = false;
        beforeReplace();
        apply(next);
        setError(null);
      },
      (err: Error) => {
        if (seq !== seqRef.current) return;
        refreshingRef.current = false;
        setError(err.message || 'Could not load history');
      },
    );
  }, [api, botId, apply, beforeReplace]);

  const loadOlder = useCallback(() => {
    const { cursor } = logRef.current;
    if (!cursor || olderRef.current) return;
    olderRef.current = true;
    const mount = mountRef.current;
    const seq = seqRef.current;
    setLoadingOlder(true);
    setOlderError(null);
    const done = () => {
      olderRef.current = false;
      setLoadingOlder(false);
    };
    listContextChanges(api.workspaceClient(), botId, { limit: HISTORY_PAGE, before: cursor }).then(
      (page) => {
        if (mount !== mountRef.current) return;
        done();
        const have = logRef.current.changes ?? [];
        const ids = new Set(have.map((c) => c.id));
        apply({ changes: [...have, ...page.changes.filter((c) => !ids.has(c.id))], cursor: page.next_cursor ?? null });
        // A re-read that overlapped this page did not cover it: flags such as
        // "undone" could be older than what it saw.
        if (refreshingRef.current || seq !== seqRef.current) load();
      },
      (err: Error) => {
        if (mount !== mountRef.current) return;
        done();
        setOlderError(err.message || 'Could not load older changes');
      },
    );
  }, [api, botId, apply, load]);

  useEffect(load, [load, revision]);
  useEffect(
    () => () => {
      mountRef.current += 1;
      seqRef.current += 1;
      olderRef.current = false;
    },
    [],
  );

  return { changes: log.changes, cursor: log.cursor, error, olderError, loadingOlder, load, loadOlder };
}
