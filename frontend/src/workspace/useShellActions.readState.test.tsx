// @vitest-environment happy-dom
import { act, useState } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ApiClient } from '../api/http';
import type { SessionRecord } from '../api/types';
import type { ConnectionState, MahcodeSocket } from '../api/ws';
import { useShellActions } from './useShellActions';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const markSessionReadMock = vi.fn<() => Promise<unknown>>();
vi.mock('../api/workspacesHttp', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../api/workspacesHttp')>();
  return { ...actual, markSessionRead: (...args: []) => markSessionReadMock(...args) };
});

function session(extra: Partial<SessionRecord> = {}): SessionRecord {
  return {
    id: 's1',
    project_id: 'p1',
    parent_session_id: null,
    agent: 'Code',
    title: 'Bot',
    status: 'idle',
    created_at: '2026-12-26T00:00:00Z',
    updated_at: '2026-12-26T00:00:00Z',
    unread: true,
    ...extra,
  };
}

function fakeSocket() {
  const stateListeners = new Set<(state: ConnectionState) => void>();
  const socket = {
    connectionState: 'open' as ConnectionState,
    onState: (cb: (state: ConnectionState) => void) => {
      stateListeners.add(cb);
      return () => stateListeners.delete(cb);
    },
    send: () => true,
  } as unknown as MahcodeSocket;
  return {
    socket,
    emitState(state: ConnectionState) {
      for (const cb of stateListeners) cb(state);
    },
  };
}

describe('useShellActions read-state sync', () => {
  let root: Root;

  beforeEach(() => {
    markSessionReadMock.mockReset();
    root = createRoot(document.createElement('div'));
  });

  afterEach(async () => {
    await act(async () => root.unmount());
  });

  it('defers markSessionRead while viewing is false until it becomes true', async () => {
    const api = { workspaceClient: () => ({}) } as unknown as ApiClient;
    const sock = fakeSocket();
    markSessionReadMock.mockResolvedValue({});
    let setViewing!: (v: boolean) => void;
    let latestUnread = true;

    function Harness() {
      const [viewing, _setViewing] = useState(false);
      const [active, setActive] = useState<SessionRecord>(session({ unread: true }));
      setViewing = _setViewing;
      latestUnread = active.unread === true;
      useShellActions({
        api,
        socket: sock.socket,
        sessions: [active],
        active,
        upsertSession: setActive,
        patchSession: (_id, fields) => setActive((prev) => ({ ...prev, ...fields })),
        upsertWorkspace: () => undefined,
        select: () => undefined,
        setActiveWorkspace: () => undefined,
        openDraftInWorkspace: () => undefined,
        viewing,
      });
      return null;
    }

    await act(async () => {
      root.render(<Harness />);
    });
    expect(markSessionReadMock).not.toHaveBeenCalled();
    expect(latestUnread).toBe(true);

    await act(async () => {
      setViewing(true);
    });
    expect(markSessionReadMock).toHaveBeenCalledTimes(1);
    expect(latestUnread).toBe(false);
  });

  it('reverts optimistic unread=false on failure without looping and retries once on reconnect', async () => {
    const api = { workspaceClient: () => ({}) } as unknown as ApiClient;
    const sock = fakeSocket();
    markSessionReadMock.mockRejectedValueOnce(new Error('offline')).mockResolvedValueOnce({});
    let latestUnread = true;

    function Harness() {
      const [active, setActive] = useState<SessionRecord>(session({ unread: true }));
      latestUnread = active.unread === true;
      useShellActions({
        api,
        socket: sock.socket,
        sessions: [active],
        active,
        upsertSession: setActive,
        patchSession: (_id, fields) => setActive((prev) => ({ ...prev, ...fields })),
        upsertWorkspace: () => undefined,
        select: () => undefined,
        setActiveWorkspace: () => undefined,
        openDraftInWorkspace: () => undefined,
        viewing: true,
      });
      return null;
    }

    await act(async () => {
      root.render(<Harness />);
    });
    expect(markSessionReadMock).toHaveBeenCalledTimes(1);
    expect(latestUnread).toBe(true);

    await act(async () => {
      sock.emitState('open');
    });
    expect(markSessionReadMock).toHaveBeenCalledTimes(2);
    expect(latestUnread).toBe(false);
  });

  it('calls markSessionRead and clears activeBotCompacted when viewing becomes true', async () => {
    const api = { workspaceClient: () => ({}) } as unknown as ApiClient;
    const sock = fakeSocket();
    markSessionReadMock.mockResolvedValue({});
    const onClearBotCompacted = vi.fn();
    let setViewing!: (v: boolean) => void;

    function Harness() {
      const [viewing, _setViewing] = useState(false);
      const [active, setActive] = useState<SessionRecord>(session({ unread: false }));
      const [compacted, setCompacted] = useState(true);
      setViewing = _setViewing;
      useShellActions({
        api,
        socket: sock.socket,
        sessions: [active],
        active,
        upsertSession: setActive,
        patchSession: (_id, fields) => setActive((prev) => ({ ...prev, ...fields })),
        upsertWorkspace: () => undefined,
        select: () => undefined,
        setActiveWorkspace: () => undefined,
        openDraftInWorkspace: () => undefined,
        viewing,
        activeBotCompacted: compacted,
        onClearBotCompacted: (sid) => {
          onClearBotCompacted(sid);
          setCompacted(false);
        },
      });
      return null;
    }

    await act(async () => {
      root.render(<Harness />);
    });
    expect(markSessionReadMock).not.toHaveBeenCalled();
    expect(onClearBotCompacted).not.toHaveBeenCalled();

    await act(async () => {
      setViewing(true);
    });
    expect(markSessionReadMock).toHaveBeenCalledTimes(1);
    expect(onClearBotCompacted).toHaveBeenCalledWith('s1');
  });
});
