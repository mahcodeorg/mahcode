// Antigravity quota polling.
//
// Polls `GET /api/antigravity/quota` every 120 s while the session's selected
// model is an Antigravity model, and refetches when the tab regains focus or
// the websocket reconnects. Stops polling and clears state when the model is
// not antigravity. Failures are silent: the last snapshot is kept and marked
// stale.

import { useCallback, useEffect, useRef, useState } from 'react';
import type { ApiClient } from '../api/http';
import type { MahcodeSocket } from '../api/ws';
import type { AntigravityQuotaSnapshot } from '../api/types';
import { isAntigravityModel, quotaRows, type QuotaRow } from './quotaModel';

const POLL_MS = 120_000;

export interface QuotaState {
  snapshot: AntigravityQuotaSnapshot | null;
  /** True when the last snapshot was served from cache / is older than the poll interval. */
  stale: boolean;
  loading: boolean;
  rows: QuotaRow[];
}

export interface UseQuota {
  state: QuotaState;
  /** Manual refetch (user-initiated refresh). */
  refresh: () => void;
}

export function useQuota({ api, socket, selectedModel }: { api: ApiClient; socket?: MahcodeSocket; selectedModel: string | null | undefined }): UseQuota {
  const antigravity = isAntigravityModel(selectedModel);
  const [snapshot, setSnapshot] = useState<AntigravityQuotaSnapshot | null>(null);
  const [stale, setStale] = useState(false);
  const [loading, setLoading] = useState(false);
  const token = useRef(0);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);

  const rows = quotaRows(snapshot ?? { groups: [] });

  const load = useCallback(() => {
    if (!isAntigravityModel(selectedModel)) return;
    const id = ++token.current;
    setLoading(true);
    api
      .getAntigravityQuota()
      .then((next) => {
        if (id !== token.current) return;
        setSnapshot(next);
        setStale(next.stale ?? false);
        setLoading(false);
      })
      .catch(() => {
        // Silent failure: keep the last data and mark it stale.
        if (id !== token.current) return;
        setStale(true);
        setLoading(false);
      });
  }, [api, selectedModel]);

  const schedule = useCallback(() => {
    if (timer.current) clearTimeout(timer.current);
    if (!isAntigravityModel(selectedModel)) return;
    timer.current = setTimeout(() => {
      load();
      schedule();
    }, POLL_MS);
  }, [load, selectedModel]);

  // Refetch on focus and on websocket reconnect.
  useEffect(() => {
    const onVisible = () => {
      if (document.visibilityState === 'visible') load();
    };
    document.addEventListener('visibilitychange', onVisible);
    let offState: (() => void) | undefined;
    if (socket) {
      offState = socket.onState((state) => {
        if (state === 'open') load();
      });
    }
    return () => {
      document.removeEventListener('visibilitychange', onVisible);
      offState?.();
    };
  }, [load, socket]);

  useEffect(() => {
    // Only poll while an Antigravity model is selected.
    if (!antigravity) {
      if (timer.current) clearTimeout(timer.current);
      timer.current = null;
      setSnapshot(null);
      setStale(false);
      setLoading(false);
      return;
    }
    load();
    schedule();
    return () => {
      if (timer.current) clearTimeout(timer.current);
      timer.current = null;
    };
  }, [antigravity, load, schedule]);

  const refresh = useCallback(() => {
    if (!isAntigravityModel(selectedModel)) return;
    load();
  }, [load, selectedModel]);

  return {
    state: { snapshot, stale, loading, rows },
    refresh,
  };
}

export { POLL_MS };
