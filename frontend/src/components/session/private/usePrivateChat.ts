import { useEffect, useRef } from 'react';
import type { BotView } from '../../../api/bots';
import type { ApiClient } from '../../../api/http';
import type { SessionRecord } from '../../../api/types';
import type { MahcodeSocket } from '../../../api/ws';

/**
 * Whether the open session is a private bot's chat. A bot's own chat follows the
 * bot; a session it started follows its record, which is fetched again whenever
 * the daemon says the history changed. Crossing over in either direction drops
 * the loaded transcript.
 */
export function usePrivateChat({
  api,
  socket,
  sessionId,
  bot,
  record,
  reload,
  onSessionChanged,
}: {
  api: ApiClient;
  socket: MahcodeSocket;
  sessionId: string;
  bot: BotView | null;
  record: SessionRecord | null;
  reload: () => void;
  onSessionChanged?: (record: SessionRecord) => void;
}): boolean {
  const isPrivate = bot ? Boolean(bot.private) : Boolean(record?.private);
  const followRecord = !bot && Boolean(record?.private);

  useEffect(() => {
    if (!followRecord) return;
    return socket.onMessage((message) => {
      if (message.kind !== 'event' || message.type !== 'session_history_changed') return;
      if (message.session_id !== sessionId) return;
      void api
        .getSession(sessionId)
        .then((next) => onSessionChanged?.(next))
        .catch(() => undefined);
    });
  }, [api, socket, sessionId, followRecord, onSessionChanged]);

  const previous = useRef({ sessionId, isPrivate });
  useEffect(() => {
    const before = previous.current;
    previous.current = { sessionId, isPrivate };
    if (before.sessionId === sessionId && before.isPrivate !== isPrivate) {
      reload();
    }
  }, [sessionId, isPrivate, reload]);

  return isPrivate;
}
