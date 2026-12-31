// The open workspace's part in notifications: show the session of a tapped one,
// and tell the phone which session is on screen.

import { useEffect, useRef } from 'react';
import { pushNative } from './native';
import { OPEN_SESSION_EVENT } from './tap';

export function useWorkspacePush(visibleSessionId: string | null, open: (sessionId: string) => void): void {
  const handler = useRef(open);
  handler.current = open;

  useEffect(() => {
    const listener = (event: Event) => handler.current((event as CustomEvent<string>).detail);
    window.addEventListener(OPEN_SESSION_EVENT, listener);
    return () => window.removeEventListener(OPEN_SESSION_EVENT, listener);
  }, []);

  useEffect(() => {
    const push = pushNative();
    if (!push) return;
    void push.setOpenSession(visibleSessionId).catch(() => undefined);
    return () => void push.setOpenSession(null).catch(() => undefined);
  }, [visibleSessionId]);
}
