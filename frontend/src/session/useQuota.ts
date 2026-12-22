// Quota polling (Antigravity, Claude, or OpenCode Go, picked from the
// selected model). Polls the provider's quota route every 120 s while the
// session's selected model maps to a quota provider (`quotaProvider`), and
// refetches when the tab regains focus or the websocket reconnects. Stops
// polling and clears state when no provider applies. Failures are silent: the
// last snapshot is kept and marked stale.

import { useCallback, useEffect, useRef, useState } from 'react';
import type { ApiClient } from '../api/http';
import type { MahcodeSocket } from '../api/ws';
import type { AntigravityQuotaSnapshot } from '../api/types';
import { quotaProvider, quotaRows, type QuotaProvider, type QuotaRow } from './quotaModel';

const POLL_MS = 120_000;

export interface QuotaState {
  provider: QuotaProvider | null;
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

export function fetchQuota(
  api: ApiClient,
  provider: QuotaProvider,
  selectedModel: string | null | undefined,
  force = false,
): Promise<AntigravityQuotaSnapshot> {
  if (provider === 'claude') return api.getClaudeQuota(force);
  if (provider === 'codex') return api.getCodexQuota();
  if (provider === 'opencode') {
    // Pass the full id; the server normalises prefixes/effort suffixes itself.
    return api.getOpenCodeQuota(selectedModel ?? '');
  }
  return api.getAntigravityQuota();
}

/** The model id the quota fetch depends on. OpenCode Go quota is per model, so
 * a model switch there must refetch (full id; the server normalises it); the
 * other providers are account-wide and ignore the model. */
export function quotaFetchModel(selectedModel: string | null | undefined): string | null {
  return quotaProvider(selectedModel) === 'opencode' ? (selectedModel ?? null) : null;
}

export function useQuota({ api, socket, selectedModel }: { api: ApiClient; socket?: MahcodeSocket; selectedModel: string | null | undefined }): UseQuota {
  const provider = quotaProvider(selectedModel);
  const quotaModel = quotaFetchModel(selectedModel);
  const [snapshot, setSnapshot] = useState<AntigravityQuotaSnapshot | null>(null);
  const [stale, setStale] = useState(false);
  const [loading, setLoading] = useState(false);
  const token = useRef(0);
  const snapshotRef = useRef<AntigravityQuotaSnapshot | null>(null);
  snapshotRef.current = snapshot;
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);

  const rows = quotaRows(snapshot ?? { groups: [] });

  const load = useCallback((force = false) => {
    if (!provider) return;
    const id = ++token.current;
    setLoading(true);
    fetchQuota(api, provider, quotaModel, force)
      .then((next) => {
        if (id !== token.current) return;
        // A transient failure (e.g. the usage endpoint rate limiting) must not
        // hide a meter that already has data: keep it and mark it stale.
        setSnapshot((prev) => keepLastGood(prev, next));
        setStale((next.stale ?? false) || (!next.available && Boolean(snapshotRef.current?.available)));
        setLoading(false);
      })
      .catch(() => {
        // Silent failure: keep the last data and mark it stale.
        if (id !== token.current) return;
        setStale(true);
        setLoading(false);
      });
  }, [api, provider, quotaModel]);

  const schedule = useCallback(() => {
    if (timer.current) clearTimeout(timer.current);
    if (!provider) return;
    timer.current = setTimeout(() => {
      load();
      schedule();
    }, POLL_MS);
  }, [load, provider]);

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
    // Switching providers (or to none) drops the previous provider's data.
    token.current++;
    setSnapshot(null);
    setStale(false);
    setLoading(false);
    if (!provider) {
      if (timer.current) clearTimeout(timer.current);
      timer.current = null;
      return;
    }
    load();
    schedule();
    return () => {
      if (timer.current) clearTimeout(timer.current);
      timer.current = null;
    };
  }, [provider, load, schedule]);

  const refresh = useCallback(() => {
    if (!provider) return;
    load(true);
  }, [load, provider]);

  return {
    state: { provider, snapshot, stale, loading, rows },
    refresh,
  };
}

/** Keep the previous snapshot when the new one is unavailable but the old one had data. */
export function keepLastGood(
  prev: AntigravityQuotaSnapshot | null,
  next: AntigravityQuotaSnapshot,
): AntigravityQuotaSnapshot {
  if (!next.available && prev?.available) {
    return { ...prev, stale: true, error: next.error ?? prev.error };
  }
  return next;
}

export { POLL_MS };
