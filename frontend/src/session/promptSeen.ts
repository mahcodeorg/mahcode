// A question or permission request that the person has in front of them counts
// as read, also while the turn still runs: the daemon then sends no push for it.

import { createContext, useContext, useEffect } from 'react';

/** Given by the workspace, which knows which session is on screen. */
export const PromptSeenContext = createContext<(sessionId: string, requestId: string) => void>(() => undefined);

export function usePromptsSeen(sessionId: string, requestIds: readonly string[]): void {
  const seen = useContext(PromptSeenContext);
  const key = requestIds.join('\n');
  useEffect(() => {
    if (!key) return;
    const report = () => {
      if (document.visibilityState === 'hidden' || !document.hasFocus()) return;
      for (const id of key.split('\n')) seen(sessionId, id);
    };
    report();
    window.addEventListener('focus', report);
    document.addEventListener('visibilitychange', report);
    return () => {
      window.removeEventListener('focus', report);
      document.removeEventListener('visibilitychange', report);
    };
  }, [seen, sessionId, key]);
}
