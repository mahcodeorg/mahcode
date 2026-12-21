// Which session (or automations route) the main pane shows, kept in the URL
// hash (`#/s/<id>`, `#/automations...`) and remembered per server.

import { useCallback, useEffect, useState } from 'react';
import type { MahcodeSocket } from '../api/ws';
import { automationHash, parseAutomationHash, type AutomationRoute } from '../lib/automations/route';
import { initialSession, isStaleSession, rememberSession } from '../store/lastSession';
import { browserStore } from '../store/servers';

export function sessionFromHash(): string | null {
  const match = /^#\/s\/([0-9a-f-]{36})$/i.exec(window.location.hash);
  return match?.[1] ?? null;
}

function replaceHash(hash: string): void {
  try {
    window.history.replaceState(null, '', hash);
  } catch {
    /* sandboxed contexts may block history access */
  }
}

export interface SessionRoute {
  activeId: string | null;
  autoRoute: AutomationRoute | null;
  select: (id: string | null) => void;
  openAutomations: (route: AutomationRoute) => void;
}

/**
 * @param loadedIds ids of the sessions known on the server, or `null` while loading
 * @param onNavigate runs on every user navigation (e.g. closes the mobile drawer)
 */
export function useSessionRoute(
  serverId: string,
  socket: MahcodeSocket,
  loadedIds: readonly string[] | null,
  onNavigate: () => void,
): SessionRoute {
  const [autoRoute, setAutoRoute] = useState<AutomationRoute | null>(() => parseAutomationHash(window.location.hash));
  const [activeId, setActiveId] = useState<string | null>(() =>
    autoRoute ? null : initialSession(browserStore(), serverId, sessionFromHash()),
  );

  const select = useCallback(
    (id: string | null) => {
      setActiveId(id);
      setAutoRoute(null);
      onNavigate();
      rememberSession(browserStore(), serverId, id);
      replaceHash(id ? `#/s/${id}` : '#/');
    },
    [serverId, onNavigate],
  );

  const openAutomations = useCallback(
    (route: AutomationRoute) => {
      setAutoRoute(route);
      setActiveId(null);
      onNavigate();
      replaceHash(automationHash(route));
    },
    [onNavigate],
  );

  // Sync the URL hash with the session restored for this server (mount only).
  useEffect(() => {
    if (activeId && sessionFromHash() !== activeId) select(activeId);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    const onHash = () => {
      const route = parseAutomationHash(window.location.hash);
      setAutoRoute(route);
      if (route) {
        setActiveId(null);
        return;
      }
      const id = sessionFromHash();
      setActiveId(id);
      rememberSession(browserStore(), serverId, id);
    };
    window.addEventListener('hashchange', onHash);
    return () => window.removeEventListener('hashchange', onHash);
  }, [serverId]);

  // A remembered or hash session that does not exist on this server falls back to the empty state.
  useEffect(() => {
    if (isStaleSession(activeId, loadedIds)) select(null);
  }, [activeId, loadedIds, select]);

  // A session deleted elsewhere (TUI, another client) that is open here.
  useEffect(
    () =>
      socket.onMessage((message) => {
        if (message.kind === 'event' && message.type === 'session_deleted' && message.session_id === activeId) select(null);
      }),
    [socket, activeId, select],
  );

  return { activeId, autoRoute, select, openAutomations };
}
