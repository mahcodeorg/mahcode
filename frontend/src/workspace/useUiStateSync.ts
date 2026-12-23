// Daemon-synced UI state (sidebar prefs, panels, active workspace) for the
// thin-client GUI (§4.7). Edits apply locally at once, are coalesced, and are
// written with `PUT /api/ui-state`; remote changes arrive as `ui_state_changed`.
// A daemon without the endpoint leaves the defaults in place (local only).

import { useCallback, useEffect, useRef, useState } from 'react';
import { ApiError } from '../api/errors';
import type { ApiClient } from '../api/http';
import { UI_SYNC_DEBOUNCE_MS, type PinnedTabItem, type UiPrefs, type UiStateDocument } from '../api/uiState';
import { getUiState, putUiState } from '../api/workspacesHttp';
import type { MahcodeSocket } from '../api/ws';
import {
  applyUiStateRemote,
  applyUiStateRemotePreservingViewport,
  buildUiStatePatch,
  defaultUiStateDocument,
  normalizeUiState,
} from '../store/sidebarPrefs';
import { isUnsupportedError, writeUiStatePatch } from './uiStateWrite';
import { applyUiStatePatch, mergeUiStatePatches, type UiStatePatch } from './uiStatePatch';

export interface UiStateSync {
  prefs: UiPrefs;
  activeWorkspaceId: string | null;
  pinnedTabs: PinnedTabItem[];
  /** The first load settled (successfully or not). */
  ready: boolean;
  update: (patch: UiStatePatch) => void;
  /** The saved bot order (see `useBotOrder`). */
  botOrder: string[];
  /**
   * Save a new bot order computed from the daemon's current one; recomputed if
   * another device wrote first. Rejects when it could not be saved.
   */
  writeBotOrder: (compute: (current: string[]) => string[]) => Promise<void>;
}

const NO_ORDER: string[] = [];
const ORDER_WRITE_ATTEMPTS = 5;

export function useUiStateSync(api: ApiClient, socket: MahcodeSocket): UiStateSync {
  const [doc, setDoc] = useState<UiStateDocument>(defaultUiStateDocument);
  const [ready, setReady] = useState(false);
  const docRef = useRef(doc);
  const pending = useRef<UiStatePatch | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const supported = useRef(true);
  const inFlight = useRef(false);
  const hasLoaded = useRef(false);

  const commit = useCallback((next: UiStateDocument) => {
    docRef.current = next;
    setDoc(next);
  }, []);

  const applyRemote = useCallback(
    (remote: UiStateDocument, preserveViewport: boolean) => {
      const next = preserveViewport
        ? applyUiStateRemotePreservingViewport(docRef.current, remote)
        : applyUiStateRemote(docRef.current, remote);
      // Re-apply queued local edits so a resync doesn't visually revert them.
      commit(pending.current ? applyUiStatePatch(next, pending.current) : next);
    },
    [commit],
  );

  const load = useCallback(
    (preserveViewport = false) => {
      getUiState(api.workspaceClient())
        .then((remote) => {
          applyRemote(remote, preserveViewport);
          hasLoaded.current = true;
        })
        .catch((err) => {
          if (isUnsupportedError(err)) supported.current = false;
        })
        .finally(() => setReady(true));
    },
    [api, applyRemote],
  );

  useEffect(() => {
    load(false);
    const offMessage = socket.onMessage((message) => {
      if (message.kind !== 'event' || message.type !== 'ui_state_changed') return;
      if (message.revision <= docRef.current.revision) return;
      if (message.state) applyRemote(message.state, hasLoaded.current);
      else load(hasLoaded.current);
    });
    // Events missed while disconnected (a sleeping phone) are not replayed.
    let wasOpen = socket.connectionState === 'open';
    const offState = socket.onState((state) => {
      if (state === 'open' && !wasOpen && hasLoaded.current) load(true);
      wasOpen = state === 'open';
    });
    return () => {
      offState();
      offMessage();
      if (timer.current) clearTimeout(timer.current);
    };
  }, [socket, load, applyRemote]);

  const flush = useCallback(() => {
    timer.current = null;
    if (inFlight.current || !supported.current) return; // re-run when the write settles
    const patch = pending.current;
    if (!patch) return;
    pending.current = null;
    inFlight.current = true;
    const client = api.workspaceClient();
    writeUiStatePatch(
      {
        put: (rev, p) => putUiState(client, buildUiStatePatch(rev, p)),
        get: () => getUiState(client),
      },
      docRef.current.revision,
      patch,
    )
      .then((saved) => {
        // Keep optimistic edits made while the write was in flight.
        const synced = normalizeUiState(saved);
        const base = pending.current ? applyUiStatePatch(synced, pending.current) : synced;
        if (saved.revision >= docRef.current.revision) commit(base);
        inFlight.current = false;
        if (pending.current) flush();
      })
      .catch((err) => {
        inFlight.current = false;
        if (isUnsupportedError(err)) {
          supported.current = false;
          return;
        }
        // Transient failure: keep the change queued for the next write and resync.
        pending.current = mergeUiStatePatches(patch, pending.current ?? {});
        load(hasLoaded.current);
      });
  }, [api, commit, load]);

  const update = useCallback(
    (patch: UiStatePatch) => {
      commit(applyUiStatePatch(docRef.current, patch));
      if (!supported.current) return;
      pending.current = mergeUiStatePatches(pending.current, patch);
      if (timer.current) clearTimeout(timer.current);
      timer.current = setTimeout(flush, UI_SYNC_DEBOUNCE_MS);
    },
    [commit, flush],
  );

  const writeBotOrder = useCallback(
    async (compute: (current: string[]) => string[]) => {
      if (!supported.current) {
        commit(applyUiStatePatch(docRef.current, { bot_order: compute(docRef.current.bot_order ?? []) }));
        return;
      }
      const client = api.workspaceClient();
      let base = docRef.current;
      for (let attempt = 1; ; attempt++) {
        try {
          const patch = { bot_order: compute(base.bot_order ?? []) };
          applyRemote(await putUiState(client, buildUiStatePatch(base.revision, patch)), true);
          return;
        } catch (err) {
          const conflict = err instanceof ApiError && err.status === 409;
          if (!conflict || attempt >= ORDER_WRITE_ATTEMPTS) throw err;
          base = await getUiState(client);
          applyRemote(base, true);
        }
      }
    },
    [api, applyRemote, commit],
  );

  return {
    botOrder: doc.bot_order ?? NO_ORDER,
    writeBotOrder,
    prefs: doc.prefs,
    activeWorkspaceId: doc.active_workspace_id,
    pinnedTabs: doc.pinned_tabs ?? [],
    ready,
    update,
  };
}
