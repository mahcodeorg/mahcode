// The open workspace's part in notifications: show the session of a tapped one,
// and tell the device which session is on screen.

import { useEffect, useRef, useState } from 'react';
import { usePushAvailable } from './availability';
import { pushNative } from './native';
import { dropOpenSession, OPEN_SESSION_EVENT, pendingOpenSession } from './tap';

/**
 * @param connected a session that could not be read is tried again once this turns true
 * @param open resolves to false when the server gave no answer; `alive` turns false with the workspace
 */
export function useWorkspacePush(
  serverId: string,
  visibleSessionId: string | null,
  connected: boolean,
  open: (sessionId: string, alive: () => boolean) => Promise<boolean>,
): void {
  const handler = useRef(open);
  handler.current = open;
  const [asked, setAsked] = useState(0);
  const running = useRef<string | null>(null);
  const alive = useRef(true);
  const available = usePushAvailable();

  useEffect(() => {
    alive.current = true;
    const listener = () => setAsked((n) => n + 1);
    window.addEventListener(OPEN_SESSION_EVENT, listener);
    return () => {
      alive.current = false;
      window.removeEventListener(OPEN_SESSION_EVENT, listener);
    };
  }, []);

  useEffect(() => {
    const sessionId = pendingOpenSession(serverId);
    if (!sessionId || running.current === sessionId) return;
    running.current = sessionId;
    void handler.current(sessionId, () => alive.current).then((done) => {
      running.current = null;
      if (done && alive.current) dropOpenSession(sessionId);
    });
  }, [serverId, asked, connected]);

  useEffect(() => {
    const push = pushNative();
    if (!push) return;
    void push.setOpenSession(visibleSessionId).catch(() => undefined);
    return () => void push.setOpenSession(null).catch(() => undefined);
  }, [visibleSessionId, available]);
}
