// Optimistic pin / archive / rename / delete for sidebar sessions, with
// rollback and a toast when the daemon rejects the change.

import { useCallback, useMemo } from 'react';
import type { ApiClient } from '../api/http';
import type { SessionRecord, UpdateSessionRequest } from '../api/types';
import { toast } from '../components/ui/Toast';
import type { WorkspaceData } from './useWorkspaceData';

export interface SessionActions {
  togglePin: (session: SessionRecord) => void;
  toggleArchive: (session: SessionRecord) => void;
  rename: (session: SessionRecord, title: string) => void;
  remove: (session: SessionRecord) => void;
}

type Optimistic = Partial<Pick<SessionRecord, 'pinned_at' | 'archived_at' | 'title'>>;

export function useSessionActions({
  api,
  data,
  onUpdated,
  onDeleted,
}: {
  api: ApiClient;
  data: Pick<WorkspaceData, 'patchSession' | 'removeSession' | 'upsertSession'>;
  /** Called with the record before and after a successful update. */
  onUpdated?: (before: SessionRecord, after: SessionRecord) => void;
  onDeleted?: (id: string) => void;
}): SessionActions {
  const { patchSession, removeSession, upsertSession } = data;

  const update = useCallback(
    async (session: SessionRecord, body: UpdateSessionRequest, optimistic: Optimistic, failure: string, unsupported?: string) => {
      const keys = Object.keys(optimistic) as (keyof Optimistic)[];
      const previous: Optimistic = {};
      for (const key of keys) previous[key] = session[key] ?? null;
      patchSession(session.id, optimistic);
      try {
        const record = await api.updateSession(session.id, body);
        if (!record || typeof record !== 'object') return;
        // Daemons without pin/archive support omit the fields: keep the local value.
        const merged: SessionRecord = { ...session, ...record };
        let missing = false;
        for (const key of keys) {
          if (!(key in record)) {
            missing = true;
            (merged as unknown as Record<string, unknown>)[key] = optimistic[key];
          }
        }
        patchSession(session.id, merged);
        onUpdated?.(session, merged);
        if (missing && unsupported) toast(unsupported);
      } catch (error) {
        patchSession(session.id, previous);
        toast(`${failure}: ${(error as Error).message}`, 'error');
      }
    },
    [api, patchSession, onUpdated],
  );

  const togglePin = useCallback(
    (session: SessionRecord) => {
      const pin = !session.pinned_at;
      void update(
        session,
        { pinned: pin },
        { pinned_at: pin ? new Date().toISOString() : null },
        pin ? 'Could not pin session' : 'Could not unpin session',
        'This server does not save pins yet; the change is local until it is updated.',
      );
    },
    [update],
  );

  const toggleArchive = useCallback(
    (session: SessionRecord) => {
      const archive = !session.archived_at;
      void update(
        session,
        { archived: archive },
        { archived_at: archive ? new Date().toISOString() : null },
        archive ? 'Could not archive session' : 'Could not unarchive session',
        'This server does not save archiving yet; the change is local until it is updated.',
      );
    },
    [update],
  );

  const rename = useCallback(
    (session: SessionRecord, title: string) => {
      const trimmed = title.trim();
      if (!trimmed || trimmed === session.title) return;
      void update(session, { title: trimmed }, { title: trimmed }, 'Could not rename session');
    },
    [update],
  );

  const remove = useCallback(
    (session: SessionRecord) => {
      removeSession(session.id);
      onDeleted?.(session.id);
      api.deleteSession(session.id).catch((error: Error) => {
        upsertSession(session);
        toast(`Could not delete session: ${error.message}`, 'error');
      });
    },
    [api, removeSession, upsertSession, onDeleted],
  );

  return useMemo(() => ({ togglePin, toggleArchive, rename, remove }), [togglePin, toggleArchive, rename, remove]);
}
