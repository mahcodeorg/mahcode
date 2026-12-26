// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { BotView } from '../api/bots';
import type { ApiClient } from '../api/http';
import type { ServerMessage } from '../api/types';
import type { ConnectionState, MahcodeSocket } from '../api/ws';
import { useBots, type UseBotsResult } from './useBots';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const listBotsMock = vi.fn<() => Promise<BotView[]>>();
vi.mock('../api/bots', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../api/bots')>();
  return { ...actual, listBots: (...args: []) => listBotsMock(...args) };
});

function makeBot(id: string, unread: boolean): BotView {
  return {
    id,
    project_id: 'p1',
    session_id: `sess-${id}`,
    name: `Bot ${id}`,
    icon: 'bot',
    color: 'purple',
    instructions: '',
    compactor_model: null,
    compactor_prompt: null,
    auto_compact_tokens: 200_000,
    auto_compact_on_idle: false,
    keep_recent_turns: 5,
    created_at: 1,
    updated_at: 1,
    status: 'idle',
    unread,
    attention: null,
    context_tokens: 0,
    selected_model: null,
    managed_session_count: 0,
    schedule_count: 0,
    latest_checkpoint: null,
  };
}

function fakeSocket() {
  const msgListeners = new Set<(msg: ServerMessage) => void>();
  const stateListeners = new Set<(state: ConnectionState) => void>();
  const socket = {
    connectionState: 'open' as ConnectionState,
    onMessage: (cb: (msg: ServerMessage) => void) => {
      msgListeners.add(cb);
      return () => msgListeners.delete(cb);
    },
    onState: (cb: (state: ConnectionState) => void) => {
      stateListeners.add(cb);
      return () => stateListeners.delete(cb);
    },
  } as unknown as MahcodeSocket;
  return {
    socket,
    emit(msg: ServerMessage) {
      for (const cb of msgListeners) cb(msg);
    },
  };
}

describe('useBots read-state sync', () => {
  let root: Root;

  beforeEach(() => {
    listBotsMock.mockReset();
    root = createRoot(document.createElement('div'));
  });

  afterEach(async () => {
    await act(async () => root.unmount());
  });

  it('immediately updates bot unread on session_read_changed before refetch resolves', async () => {
    const api = { workspaceClient: () => ({}) } as unknown as ApiClient;
    const sock = fakeSocket();
    listBotsMock.mockResolvedValueOnce([makeBot('1', true)]);
    let latest!: UseBotsResult;
    function Harness() {
      latest = useBots(api, sock.socket);
      return null;
    }

    await act(async () => {
      root.render(<Harness />);
    });
    expect(latest.bots[0]?.unread).toBe(true);

    // Keep the subsequent refetch pending so we verify the optimistic update happens first.
    let resolveRefetch!: (value: BotView[]) => void;
    listBotsMock.mockReturnValueOnce(
      new Promise<BotView[]>((resolve) => {
        resolveRefetch = resolve;
      }),
    );

    await act(async () => {
      sock.emit({
        kind: 'event',
        type: 'session_read_changed',
        session_id: 'sess-1',
        last_read_at: '2026-12-26T12:00:00Z',
        unread: false,
      });
    });

    expect(latest.bots[0]?.unread).toBe(false);
    expect(listBotsMock).toHaveBeenCalledTimes(2);

    await act(async () => {
      resolveRefetch([makeBot('1', false)]);
    });
    expect(latest.bots[0]?.unread).toBe(false);
  });

  it('refreshes bots when the document becomes visible again', async () => {
    const api = { workspaceClient: () => ({}) } as unknown as ApiClient;
    const sock = fakeSocket();
    listBotsMock.mockResolvedValue([makeBot('1', true)]);
    function Harness() {
      useBots(api, sock.socket);
      return null;
    }

    await act(async () => {
      root.render(<Harness />);
    });
    expect(listBotsMock).toHaveBeenCalledTimes(1);

    Object.defineProperty(document, 'visibilityState', { configurable: true, value: 'visible' });
    await act(async () => {
      document.dispatchEvent(new Event('visibilitychange'));
    });
    expect(listBotsMock).toHaveBeenCalledTimes(2);
  });

  it('sets compacted_since_read on compaction_completed and clears it on session_read_changed(unread: false)', async () => {
    const api = { workspaceClient: () => ({}) } as unknown as ApiClient;
    const sock = fakeSocket();
    listBotsMock.mockResolvedValueOnce([{ ...makeBot('1', false), compacted_since_read: false }]);
    let latest!: UseBotsResult;
    function Harness() {
      latest = useBots(api, sock.socket);
      return null;
    }

    await act(async () => {
      root.render(<Harness />);
    });
    expect(latest.bots[0]?.compacted_since_read).toBe(false);

    let resolveCompactRefetch!: (value: BotView[]) => void;
    listBotsMock.mockReturnValueOnce(
      new Promise<BotView[]>((resolve) => {
        resolveCompactRefetch = resolve;
      }),
    );

    await act(async () => {
      sock.emit({
        kind: 'event',
        type: 'compaction_completed',
        session_id: 'sess-1',
        original_message_count: 40,
        compacted_message_count: 10,
        tokens_before: 100_000,
        tokens_after: 15_000,
      });
    });
    expect(latest.bots[0]?.compacted_since_read).toBe(true);
    expect(latest.bots[0]?.context_tokens).toBe(15_000);

    await act(async () => {
      resolveCompactRefetch([{ ...makeBot('1', false), compacted_since_read: true }]);
    });

    let resolveReadRefetch!: (value: BotView[]) => void;
    listBotsMock.mockReturnValueOnce(
      new Promise<BotView[]>((resolve) => {
        resolveReadRefetch = resolve;
      }),
    );

    await act(async () => {
      sock.emit({
        kind: 'event',
        type: 'session_read_changed',
        session_id: 'sess-1',
        last_read_at: new Date().toISOString(),
        unread: false,
      });
    });
    expect(latest.bots[0]?.compacted_since_read).toBe(false);

    await act(async () => {
      resolveReadRefetch([{ ...makeBot('1', false), compacted_since_read: false }]);
    });
    expect(latest.bots[0]?.compacted_since_read).toBe(false);
  });

  it('does not set compacted_since_read on a noop compaction_completed', async () => {
    const api = { workspaceClient: () => ({}) } as unknown as ApiClient;
    const sock = fakeSocket();
    listBotsMock.mockResolvedValueOnce([{ ...makeBot('1', false), compacted_since_read: false }]);
    let latest!: UseBotsResult;
    function Harness() {
      latest = useBots(api, sock.socket);
      return null;
    }

    await act(async () => {
      root.render(<Harness />);
    });
    expect(latest.bots[0]?.compacted_since_read).toBe(false);

    let resolveRefetch!: (value: BotView[]) => void;
    listBotsMock.mockReturnValueOnce(
      new Promise<BotView[]>((resolve) => {
        resolveRefetch = resolve;
      }),
    );

    await act(async () => {
      sock.emit({
        kind: 'event',
        type: 'compaction_completed',
        session_id: 'sess-1',
        original_message_count: 5,
        compacted_message_count: 0,
        tokens_before: 10_000,
        tokens_after: 10_000,
      });
    });
    expect(latest.bots[0]?.compacted_since_read).toBe(false);

    await act(async () => {
      resolveRefetch([{ ...makeBot('1', false), compacted_since_read: false }]);
    });
    expect(latest.bots[0]?.compacted_since_read).toBe(false);
  });

  it('does not wipe compacted_since_read when session_read_changed carries a stale pre-compaction last_read_at', async () => {
    const api = { workspaceClient: () => ({}) } as unknown as ApiClient;
    const sock = fakeSocket();
    listBotsMock.mockResolvedValueOnce([{ ...makeBot('1', false), compacted_since_read: false }]);
    let latest!: UseBotsResult;
    function Harness() {
      latest = useBots(api, sock.socket);
      return null;
    }

    await act(async () => {
      root.render(<Harness />);
    });

    const staleReadAt = new Date(Date.now() - 60_000).toISOString();
    let resolveCompactRefetch!: (value: BotView[]) => void;
    listBotsMock.mockReturnValueOnce(
      new Promise<BotView[]>((resolve) => {
        resolveCompactRefetch = resolve;
      }),
    );

    await act(async () => {
      sock.emit({
        kind: 'event',
        type: 'compaction_completed',
        session_id: 'sess-1',
        original_message_count: 40,
        compacted_message_count: 10,
        tokens_before: 100_000,
        tokens_after: 15_000,
      });
    });
    expect(latest.bots[0]?.compacted_since_read).toBe(true);

    // Immediate stale SessionReadChanged from bot_compactor before refreshBots resolves.
    let resolveReadRefetch!: (value: BotView[]) => void;
    listBotsMock.mockReturnValueOnce(
      new Promise<BotView[]>((resolve) => {
        resolveReadRefetch = resolve;
      }),
    );

    await act(async () => {
      sock.emit({
        kind: 'event',
        type: 'session_read_changed',
        session_id: 'sess-1',
        last_read_at: staleReadAt,
        unread: false,
      });
    });
    expect(latest.bots[0]?.compacted_since_read).toBe(true);

    await act(async () => {
      resolveCompactRefetch([{ ...makeBot('1', false), compacted_since_read: true }]);
      resolveReadRefetch([{ ...makeBot('1', false), compacted_since_read: true }]);
    });
    expect(latest.bots[0]?.compacted_since_read).toBe(true);
  });

  it('clears compacted_since_read when session_read_changed carries last_read_at >= latest_checkpoint.created_at', async () => {
    const api = { workspaceClient: () => ({}) } as unknown as ApiClient;
    const sock = fakeSocket();
    const checkpointAt = Date.now() - 10_000;
    listBotsMock.mockResolvedValueOnce([
      {
        ...makeBot('1', false),
        compacted_since_read: true,
        latest_checkpoint: {
          id: 'cp-1',
          bot_id: '1',
          session_id: 'sess-1',
          summary: 'Summary',
          tail_start_message_id: null,
          divider_message_id: null,
          compactor_model: 'test-model',
          context_tokens_before: 100_000,
          pending_external_seed: false,
          created_at: checkpointAt,
        },
      },
    ]);
    let latest!: UseBotsResult;
    function Harness() {
      latest = useBots(api, sock.socket);
      return null;
    }

    await act(async () => {
      root.render(<Harness />);
    });
    expect(latest.bots[0]?.compacted_since_read).toBe(true);

    // An older read timestamp than the checkpoint must NOT clear.
    let resolveOlderRefetch!: (value: BotView[]) => void;
    listBotsMock.mockReturnValueOnce(
      new Promise<BotView[]>((resolve) => {
        resolveOlderRefetch = resolve;
      }),
    );

    await act(async () => {
      sock.emit({
        kind: 'event',
        type: 'session_read_changed',
        session_id: 'sess-1',
        last_read_at: new Date(checkpointAt - 5_000).toISOString(),
        unread: false,
      });
    });
    expect(latest.bots[0]?.compacted_since_read).toBe(true);

    await act(async () => {
      resolveOlderRefetch([
        {
          ...makeBot('1', false),
          compacted_since_read: true,
          latest_checkpoint: latest.bots[0]!.latest_checkpoint,
        },
      ]);
    });

    // A read timestamp >= checkpoint.created_at MUST clear.
    let resolveNewerRefetch!: (value: BotView[]) => void;
    listBotsMock.mockReturnValueOnce(
      new Promise<BotView[]>((resolve) => {
        resolveNewerRefetch = resolve;
      }),
    );

    await act(async () => {
      sock.emit({
        kind: 'event',
        type: 'session_read_changed',
        session_id: 'sess-1',
        last_read_at: new Date(checkpointAt + 1_000).toISOString(),
        unread: false,
      });
    });
    expect(latest.bots[0]?.compacted_since_read).toBe(false);

    await act(async () => {
      resolveNewerRefetch([{ ...makeBot('1', false), compacted_since_read: false }]);
    });
    expect(latest.bots[0]?.compacted_since_read).toBe(false);
  });
});
