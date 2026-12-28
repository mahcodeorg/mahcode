// React hook managing Project Bots state for one daemon connection.

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  compactBot as apiCompactBot,
  createBot as apiCreateBot,
  createPersonalBot as apiCreatePersonalBot,
  deleteBot as apiDeleteBot,
  forkBot as apiForkBot,
  listBots as apiListBots,
  updateBot as apiUpdateBot,
  type BotCompactOutcome,
  type BotView,
  type CreateBotRequest,
  type CreatePersonalBotRequest,
  type ForkBotRequest,
  type PatchBotRequest,
} from '../api/bots';
import type { ApiClient } from '../api/http';
import type { MahcodeSocket } from '../api/ws';

export interface UseBotsResult {
  bots: BotView[];
  botsByProject: ReadonlyMap<string, BotView[]>;
  botSessionIds: ReadonlySet<string>;
  compactingSessionIds: ReadonlySet<string>;
  botBySessionId: (sessionId: string | null | undefined) => BotView | undefined;
  loading: boolean;
  error: string | null;
  refreshBots: () => Promise<void>;
  clearCompactedHint: (sessionId: string) => void;
  createBot: (projectId: string, body: CreateBotRequest) => Promise<BotView>;
  updateBot: (botId: string, patch: PatchBotRequest) => Promise<BotView>;
  createPersonalBot: (body: CreatePersonalBotRequest) => Promise<BotView>;
  forkBot: (botId: string, body: ForkBotRequest) => Promise<BotView>;
  deleteBot: (botId: string, deleteFolder?: boolean) => Promise<void>;
  compactBot: (botId: string) => Promise<BotCompactOutcome>;
}

/**
 * Fetches Project Bots for the active host and keeps them refreshed when
 * session status/deletion/attention events arrive or the socket reconnects.
 */
export function useBots(api: ApiClient, socket: MahcodeSocket): UseBotsResult {
  const [bots, setBots] = useState<BotView[]>([]);
  const [compactingSessionIds, setCompactingSessionIds] = useState<Set<string>>(() => new Set());
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const aliveRef = useRef(true);
  const botSessionIdsRef = useRef<Set<string>>(new Set());
  const botsRef = useRef<BotView[]>([]);
  const fetchSeqRef = useRef(0);
  const recentCompactionAtRef = useRef<Map<string, number>>(new Map());

  useEffect(() => {
    botsRef.current = bots;
  }, [bots]);

  useEffect(() => {
    aliveRef.current = true;
    return () => {
      aliveRef.current = false;
    };
  }, []);

  const refreshBots = useCallback(async () => {
    // Only the newest request may apply: a slower, older response is stale.
    const seq = ++fetchSeqRef.current;
    try {
      const next = await apiListBots(api.workspaceClient());
      if (!aliveRef.current || seq !== fetchSeqRef.current) return;
      setBots(Array.isArray(next) ? next : []);
      setError(null);
    } catch (err) {
      if (!aliveRef.current || seq !== fetchSeqRef.current) return;
      setError((err as Error).message || 'Could not load project bots');
    } finally {
      if (aliveRef.current) setLoading(false);
    }
  }, [api]);

  useEffect(() => {
    setLoading(true);
    void refreshBots();
  }, [refreshBots]);

  const botSessionIds = useMemo(() => {
    const ids = new Set<string>();
    for (const bot of bots) ids.add(bot.session_id);
    return ids;
  }, [bots]);

  useEffect(() => {
    botSessionIdsRef.current = botSessionIds;
  }, [botSessionIds]);

  useEffect(() => {
    const offMsg = socket.onMessage((msg) => {
      if (msg.kind !== 'event') return;
      if (msg.type === 'bot_access_changed') {
        void refreshBots();
        return;
      }
      if (msg.type === 'session_migration_started' || msg.type === 'session_migration_finished') {
        if (botSessionIdsRef.current.has(msg.session_id)) {
          const summarizing = msg.type === 'session_migration_started';
          setBots((prev) => prev.map((b) => (b.session_id === msg.session_id ? { ...b, summarizing } : b)));
          void refreshBots();
        }
        return;
      }
      if (msg.type === 'compaction_started') {
        if (botSessionIdsRef.current.has(msg.session_id)) {
          setCompactingSessionIds((prev) => {
            if (prev.has(msg.session_id)) return prev;
            const next = new Set(prev);
            next.add(msg.session_id);
            return next;
          });
          setBots((prev) =>
            prev.map((b) =>
              b.session_id === msg.session_id ? { ...b, compacting: true, status: 'running' } : b,
            ),
          );
          void refreshBots();
        }
        return;
      }
      if (
        (msg.type === 'compaction_completed' || msg.type === 'error_occurred') &&
        msg.session_id
      ) {
        const sid = msg.session_id;
        setCompactingSessionIds((prev) => {
          if (!prev.has(sid)) return prev;
          const next = new Set(prev);
          next.delete(sid);
          return next;
        });
        if (botSessionIdsRef.current.has(sid)) {
          const compacted =
            msg.type === 'compaction_completed' && msg.compacted_message_count > 0;
          if (compacted) {
            recentCompactionAtRef.current.set(sid, Date.now());
          }
          setBots((prev) =>
            prev.map((b) =>
              b.session_id === sid
                ? msg.type === 'compaction_completed'
                  ? {
                      ...b,
                      compacting: false,
                      ...(compacted ? { compacted_since_read: true } : null),
                      context_tokens: msg.tokens_after,
                    }
                  : { ...b, compacting: false }
                : b,
            ),
          );
          void refreshBots();
        }
        return;
      }
      if (msg.type === 'session_read_changed') {
        if (botSessionIdsRef.current.has(msg.session_id)) {
          const readMs = msg.last_read_at !== null ? Date.parse(msg.last_read_at) : NaN;
          const recentCompactionAt = recentCompactionAtRef.current.get(msg.session_id) ?? null;
          setBots((prev) =>
            prev.map((b) => {
              if (b.session_id !== msg.session_id) return b;
              const checkpointAt = b.latest_checkpoint?.created_at ?? null;
              const canClearCompacted =
                !msg.unread &&
                msg.last_read_at !== null &&
                Number.isFinite(readMs) &&
                (checkpointAt === null || readMs >= checkpointAt) &&
                (recentCompactionAt === null || readMs >= recentCompactionAt - 5000);
              if (canClearCompacted) {
                recentCompactionAtRef.current.delete(msg.session_id);
              }
              return {
                ...b,
                unread: msg.unread,
                ...(canClearCompacted ? { compacted_since_read: false } : null),
              };
            }),
          );
          void refreshBots();
        }
        return;
      }
      if (
        msg.type === 'session_status_changed' ||
        msg.type === 'session_deleted' ||
        msg.type === 'session_attention_changed' ||
        msg.type === 'session_history_changed' ||
        msg.type === 'session_renamed'
      ) {
        if (msg.type === 'session_deleted' || (msg.type === 'session_status_changed' && msg.status !== 'running')) {
          setCompactingSessionIds((prev) => {
            if (!prev.has(msg.session_id)) return prev;
            const next = new Set(prev);
            next.delete(msg.session_id);
            return next;
          });
          if (msg.type === 'session_status_changed') {
            setBots((prev) =>
              prev.some((b) => b.session_id === msg.session_id && b.compacting)
                ? prev.map((b) => (b.session_id === msg.session_id ? { ...b, compacting: false } : b))
                : prev,
            );
          }
        }
        if (botSessionIdsRef.current.has(msg.session_id)) {
          void refreshBots();
        }
      }
    });
    const offState = socket.onState((state) => {
      if (state === 'open') void refreshBots();
    });
    const onVisible = () => {
      if (document.visibilityState === 'visible') void refreshBots();
    };
    document.addEventListener('visibilitychange', onVisible);
    return () => {
      offMsg();
      offState();
      document.removeEventListener('visibilitychange', onVisible);
    };
  }, [socket, refreshBots]);

  const botsByProject = useMemo(() => {
    const map = new Map<string, BotView[]>();
    for (const bot of bots) {
      const existing = map.get(bot.project_id);
      if (existing) existing.push(bot);
      else map.set(bot.project_id, [bot]);
    }
    return map;
  }, [bots]);

  const bySession = useMemo(() => {
    const map = new Map<string, BotView>();
    for (const bot of bots) map.set(bot.session_id, bot);
    return map;
  }, [bots]);

  const botBySessionId = useCallback(
    (sessionId: string | null | undefined) => (sessionId ? bySession.get(sessionId) : undefined),
    [bySession],
  );

  const clearCompactedHint = useCallback((sessionId: string) => {
    recentCompactionAtRef.current.delete(sessionId);
    setBots((prev) =>
      prev.some((b) => b.session_id === sessionId && b.compacted_since_read)
        ? prev.map((b) => (b.session_id === sessionId ? { ...b, compacted_since_read: false } : b))
        : prev,
    );
  }, []);

  const createBot = useCallback(
    async (projectId: string, body: CreateBotRequest) => {
      const created = await apiCreateBot(api.workspaceClient(), projectId, body);
      setBots((prev) => [...prev.filter((b) => b.id !== created.id), created]);
      return created;
    },
    [api],
  );

  const createPersonalBot = useCallback(
    async (body: CreatePersonalBotRequest) => {
      const created = await apiCreatePersonalBot(api.workspaceClient(), body);
      setBots((prev) => [...prev.filter((b) => b.id !== created.id), created]);
      return created;
    },
    [api],
  );

  const forkBot = useCallback(
    async (botId: string, body: ForkBotRequest) => {
      const created = await apiForkBot(api.workspaceClient(), botId, body);
      setBots((prev) => [...prev.filter((b) => b.id !== created.id), created]);
      return created;
    },
    [api],
  );

  const updateBot = useCallback(
    async (botId: string, patch: PatchBotRequest) => {
      const updated = await apiUpdateBot(api.workspaceClient(), botId, patch);
      setBots((prev) => prev.map((b) => (b.id === updated.id ? updated : b)));
      return updated;
    },
    [api],
  );

  const deleteBot = useCallback(
    async (botId: string, deleteFolder?: boolean) => {
      await apiDeleteBot(api.workspaceClient(), botId, deleteFolder);
      setBots((prev) => prev.filter((b) => b.id !== botId));
    },
    [api],
  );

  const compactBot = useCallback(
    async (botId: string) => {
      const targetSessionId = botsRef.current.find((b) => b.id === botId)?.session_id;
      if (targetSessionId) {
        setCompactingSessionIds((prev) => {
          if (prev.has(targetSessionId)) return prev;
          const next = new Set(prev);
          next.add(targetSessionId);
          return next;
        });
      }
      try {
        const outcome = await apiCompactBot(api.workspaceClient(), botId);
        void refreshBots();
        return outcome;
      } finally {
        if (targetSessionId) {
          setCompactingSessionIds((prev) => {
            if (!prev.has(targetSessionId)) return prev;
            const next = new Set(prev);
            next.delete(targetSessionId);
            return next;
          });
        }
      }
    },
    [api, refreshBots],
  );

  return {
    bots,
    botsByProject,
    botSessionIds,
    compactingSessionIds,
    botBySessionId,
    loading,
    error,
    refreshBots,
    clearCompactedHint,
    createBot,
    createPersonalBot,
    forkBot,
    updateBot,
    deleteBot,
    compactBot,
  };
}
