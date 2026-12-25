// One bot's folder access, reloaded when the daemon says it changed.

import { useCallback, useEffect, useRef, useState } from 'react';
import { botAccessApi, type BotAccess, type BotAccessApi } from '../api/access';
import type { ApiClient } from '../api/http';
import type { MahcodeSocket } from '../api/ws';

export interface BotAccessState {
  access: BotAccess | null;
  /** Why the last change did not happen. */
  error: string | null;
  busy: boolean;
  /** Run a change; true when it happened. */
  act: (change: (api: BotAccessApi) => Promise<BotAccess>) => Promise<boolean>;
}

/** Pass no `botId` to stay idle (project bots, plain sessions). */
export function useBotAccess(
  api: ApiClient | undefined,
  botId: string | undefined,
  socket?: MahcodeSocket,
  /** Anything that should make it reload, such as a privacy switch. */
  stamp?: unknown,
): BotAccessState {
  const [loaded, setLoaded] = useState<{ botId: string; access: BotAccess } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const sequence = useRef(0);

  const load = useCallback(async () => {
    if (!api || !botId) return;
    const seq = ++sequence.current;
    try {
      const access = await botAccessApi(api.workspaceClient(), botId).get();
      // An older daemon has no such list.
      if (seq === sequence.current && Array.isArray(access?.requests)) setLoaded({ botId, access });
    } catch {
      // Kept as it was; the next event tries again.
    }
  }, [api, botId]);

  useEffect(() => {
    setError(null);
    void load();
  }, [load, stamp]);

  useEffect(() => {
    if (!socket || !botId) return;
    const offMessage = socket.onMessage((message) => {
      if (message.kind === 'event' && message.type === 'bot_access_changed' && message.bot_id === botId) {
        void load();
      }
    });
    const offState = socket.onState((state) => {
      if (state === 'open') void load();
    });
    return () => {
      offMessage();
      offState();
    };
  }, [socket, botId, load]);

  const act = useCallback<BotAccessState['act']>(
    async (change) => {
      if (!api || !botId) return false;
      setBusy(true);
      setError(null);
      try {
        const access = await change(botAccessApi(api.workspaceClient(), botId));
        sequence.current += 1;
        setLoaded({ botId, access });
        return true;
      } catch (err) {
        setError((err as Error).message || 'That did not work.');
        void load();
        return false;
      } finally {
        setBusy(false);
      }
    },
    [api, botId, load],
  );

  return { access: loaded && loaded.botId === botId ? loaded.access : null, error, busy, act };
}
