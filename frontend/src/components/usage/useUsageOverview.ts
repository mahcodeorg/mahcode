import { useCallback, useEffect, useRef, useState } from 'react';
import { ApiError } from '../../api/errors';
import type { ApiClient } from '../../api/http';
import {
  DEFAULT_USAGE_PREFS,
  type ProviderUsage,
  type UsageOverview,
  type UsageProviderId,
} from '../../api/usage';
import type { MahcodeSocket } from '../../api/ws';
import { STATUS_POLL_MS } from '../../workspace/useStatusPolling';

export interface UsageOverviewState {
  overview: UsageOverview | null;
  refreshing: Set<UsageProviderId>;
  refresh: (id: UsageProviderId) => Promise<void>;
  refreshAll: () => Promise<void>;
  error: string | null;
}

function isNotFound(err: unknown): boolean {
  return err instanceof ApiError && err.status === 404;
}

function errorMessage(err: unknown): string {
  if (err instanceof ApiError) return err.detail || err.message;
  if (err instanceof Error) return err.message;
  return String(err);
}

function mergeProvider(prev: UsageOverview | null, next: ProviderUsage): UsageOverview {
  if (!prev) return { providers: [next] };
  const idx = prev.providers.findIndex((p) => p.id === next.id);
  if (idx < 0) return { providers: [...prev.providers, next] };
  const providers = prev.providers.slice();
  providers[idx] = next;
  return { providers };
}

export function useUsageOverview(
  api?: ApiClient,
  socket?: MahcodeSocket,
  pollIntervalMs = STATUS_POLL_MS,
): UsageOverviewState {
  const [overview, setOverview] = useState<UsageOverview | null>(null);
  const [refreshing, setRefreshing] = useState<Set<UsageProviderId>>(() => new Set());
  const [error, setError] = useState<string | null>(null);

  const mountedRef = useRef(true);
  const seqRef = useRef(0);
  const fullSeqRef = useRef(0);
  const overviewRef = useRef<UsageOverview | null>(null);
  overviewRef.current = overview;

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const load = useCallback(async () => {
    if (!api) return;
    const seq = ++seqRef.current;
    fullSeqRef.current = seq;
    try {
      const next = await api.getUsage();
      if (!mountedRef.current || seq !== fullSeqRef.current) return;
      setOverview(next);
      setError(null);
    } catch (err) {
      if (!mountedRef.current || seq !== fullSeqRef.current) return;
      if (isNotFound(err)) {
        setOverview(null);
        setError(null);
      } else {
        setError(errorMessage(err));
      }
    }
  }, [api]);

  useEffect(() => {
    setOverview(null);
    setError(null);
    setRefreshing(new Set());
    if (!api) return;

    const run = () => {
      void load();
    };
    const onVisible = () => {
      if (document.visibilityState === 'visible') run();
    };

    run();
    const timer = setInterval(run, pollIntervalMs);
    document.addEventListener('visibilitychange', onVisible);
    window.addEventListener('focus', run);
    const offSocket = socket?.onMessage((message) => {
      if (message.kind === 'event' && message.type === 'usage_updated') {
        run();
      }
    });

    return () => {
      clearInterval(timer);
      document.removeEventListener('visibilitychange', onVisible);
      window.removeEventListener('focus', run);
      offSocket?.();
    };
  }, [api, socket, pollIntervalMs, load]);

  const refresh = useCallback(
    async (id: UsageProviderId) => {
      if (!api) return;
      const seq = ++seqRef.current;
      setRefreshing((prev) => {
        const next = new Set(prev);
        next.add(id);
        return next;
      });
      try {
        const updated = await api.refreshUsage(id);
        if (!mountedRef.current || fullSeqRef.current > seq) return;
        setOverview((prev) => mergeProvider(prev, updated));
        setError(null);
      } catch (err) {
        if (!mountedRef.current || fullSeqRef.current > seq) return;
        if (isNotFound(err)) {
          setOverview(null);
          setError(null);
        } else {
          setError(errorMessage(err));
        }
      } finally {
        if (mountedRef.current) {
          setRefreshing((prev) => {
            if (!prev.has(id)) return prev;
            const next = new Set(prev);
            next.delete(id);
            return next;
          });
        }
      }
    },
    [api],
  );

  const refreshAll = useCallback(async () => {
    if (!api) return;
    const seq = ++seqRef.current;
    fullSeqRef.current = seq;
    const ids =
      overviewRef.current?.providers.map((p) => p.id) ?? DEFAULT_USAGE_PREFS.order;
    setRefreshing((prev) => {
      const next = new Set(prev);
      for (const id of ids) next.add(id);
      return next;
    });
    try {
      const next = await api.refreshUsage();
      if (!mountedRef.current || seq !== fullSeqRef.current) return;
      setOverview(next);
      setError(null);
    } catch (err) {
      if (!mountedRef.current || seq !== fullSeqRef.current) return;
      if (isNotFound(err)) {
        setOverview(null);
        setError(null);
      } else {
        setError(errorMessage(err));
      }
    } finally {
      if (mountedRef.current) {
        setRefreshing((prev) => {
          const next = new Set(prev);
          for (const id of ids) next.delete(id);
          return next;
        });
      }
    }
  }, [api]);

  return { overview, refreshing, refresh, refreshAll, error };
}
