// @vitest-environment happy-dom
// The chat stays usable while a compaction runs, and only then.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ApiClient } from '../../api/http';
import type { ServerMessage, SessionRecord } from '../../api/types';
import type { MahcodeSocket } from '../../api/ws';
import { SessionPane } from './SessionPane';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let listeners: ((message: ServerMessage) => void)[] = [];
const send = vi.fn((_command: { command: string }) => true);
const cancelSession = vi.fn(async () => null);

const record: SessionRecord = {
  id: 's1',
  project_id: 'p1',
  parent_session_id: null,
  agent: 'coder',
  title: 'Chat',
  status: 'idle',
  created_at: '2026-12-23T00:00:00Z',
  updated_at: '2026-12-23T00:00:00Z',
};

const stubs: Record<string, unknown> = {
  listMessages: async () => [],
  listMessagesPage: async () => ({ messages: [], hasMore: false }),
  getSession: async () => record,
  listProcesses: async () => [],
  listSessionProcesses: async () => [],
  listTerminals: async () => [],
  getQuota: async () => null,
  cancelSession,
};
const api = new Proxy(stubs, { get: (target, name: string) => target[name] ?? (async () => null) }) as unknown as ApiClient;

const socket = {
  onMessage: (listener: (message: ServerMessage) => void) => {
    listeners.push(listener);
    return () => listeners.splice(listeners.indexOf(listener), 1);
  },
  onState: () => () => undefined,
  onResume: () => () => undefined,
  onConnection: () => () => undefined,
  send,
  subscribe: () => undefined,
  watch: () => () => undefined,
} as unknown as MahcodeSocket;

let host: HTMLDivElement;
let root: Root;

const emit = (body: Record<string, unknown>) =>
  act(async () => {
    for (const listener of [...listeners]) listener({ kind: 'event', session_id: 's1', ...body } as ServerMessage);
  });

beforeEach(async () => {
  listeners = [];
  send.mockClear();
  cancelSession.mockClear();
  vi.useFakeTimers();
  host = document.body.appendChild(document.createElement('div'));
  root = createRoot(host);
  await act(async () =>
    root.render(
      <SessionPane
        api={api}
        socket={socket}
        server={{ id: 'srv', name: 'Local', baseUrl: 'http://127.0.0.1:1', token: '', kind: 'direct' }}
        sessionId="s1"
        record={record}
        models={[]}
        connection="open"
        onOpenMenu={() => undefined}
        onSessionChanged={() => undefined}
      />,
    ),
  );
  // The history fetch starts on the subscribe ack or after its timeout.
  await act(async () => void (await vi.advanceTimersByTimeAsync(10_000)));
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.useRealTimers();
});

const textbox = () => host.querySelector('textarea')!;

function type(value: string) {
  const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!;
  act(() => {
    setter.call(textbox(), value);
    textbox().dispatchEvent(new Event('input', { bubbles: true }));
  });
}

const startCompaction = async () => {
  await emit({ type: 'session_status_changed', status: 'running' });
  await emit({ type: 'compaction_started' });
};

describe('the composer across a compaction', () => {
  it('keeps the same enabled textarea with its text, focus and cursor', async () => {
    const before = textbox();
    act(() => before.focus());
    type('half a sentence');
    act(() => before.setSelectionRange(4, 4));
    for (const step of [
      startCompaction,
      () => emit({ type: 'compaction_completed', compacted_message_count: 2, tokens_before: 9, tokens_after: 1, summary: 'S' }),
      () => emit({ type: 'session_status_changed', status: 'idle' }),
    ]) {
      await step();
      expect(textbox()).toBe(before);
      expect(before.disabled).toBe(false);
      expect(before.value).toBe('half a sentence');
      expect(document.activeElement).toBe(before);
      expect(before.selectionStart).toBe(4);
    }
  });

  it('sends during the compaction and shows what the message waits for', async () => {
    await startCompaction();
    type('are you there?');
    await act(async () => host.querySelector<HTMLButtonElement>('button[aria-label="Send"]')!.click());
    expect(send).toHaveBeenCalledWith(expect.objectContaining({ command: 'steer', content: 'are you there?' }));
    expect(textbox().value).toBe('');
    expect(host.textContent).toContain('Sending after compaction');
  });

  it('stops only the compaction, leaving waiting messages to the daemon', async () => {
    await startCompaction();
    await act(async () => host.querySelector<HTMLButtonElement>('button[aria-label="Stop"]')!.click());
    expect(send).toHaveBeenCalledWith({ command: 'cancel', session_id: 's1' });
    expect(cancelSession).not.toHaveBeenCalled();
  });

  it('keeps the composer open while the chat is summarized for a model switch', async () => {
    await emit({ type: 'session_migration_started', from: 'A', from_key: 'a', to: 'B', to_key: 'b', strategy: 'summarize', headline: 'Summarizing the earlier conversation…' });
    await startCompaction();
    expect(textbox().disabled).toBe(false);
    expect(textbox().placeholder).toBe('Message sends after the summary');
    expect(host.textContent).not.toContain('Compacting context');
    type('one more thing');
    await act(async () => host.querySelector<HTMLButtonElement>('button[aria-label="Send"]')!.click());
    expect(send).toHaveBeenCalledWith(expect.objectContaining({ command: 'steer', content: 'one more thing' }));
    expect(textbox().value).toBe('');
  });

  it('shows the clickable Compacting badge in desktopTabs mode and opens the live inspector', async () => {
    const getCompactionLive = vi.fn(async () => ({
      live: {
        seq: 1,
        active: true,
        status: 'running',
        model: 'test-model',
        started_at_ms: Date.now(),
        elapsed_ms: 1000,
        stage: 'writing',
        queued: false,
        retry: null,
        attempt: 1,
        quality_retry_reason: null,
        input: null,
        thinking_text: '',
        thinking_chars: 0,
        thinking_truncated: false,
        output_text: 'Drafting summary',
        output_chars: 16,
        output_truncated: false,
        words: 2,
        tokens_after: null,
        compacted_message_count: null,
        error: null,
      },
    }));
    stubs.getCompactionLive = getCompactionLive;
    try {
      await act(async () =>
        root.render(
          <SessionPane
            api={api}
            socket={socket}
            server={{ id: 'srv', name: 'Local', baseUrl: 'http://127.0.0.1:1', token: '', kind: 'direct' }}
            sessionId="s1"
            record={record}
            models={[]}
            connection="open"
            onOpenMenu={() => undefined}
            onSessionChanged={() => undefined}
            desktopTabs
          />,
        ),
      );
      await startCompaction();
      const badge = host.querySelector<HTMLButtonElement>('button[aria-label="Inspect live compaction"]');
      expect(badge).not.toBeNull();
      expect(badge?.textContent).toContain('Compacting');
      await act(async () => badge!.click());
      expect(getCompactionLive).toHaveBeenCalledWith('s1');
      expect(document.body.textContent).toContain('Drafting summary');
    } finally {
      delete stubs.getCompactionLive;
    }
  });

  it('clicking the bottom Compacting context status line opens the live compaction inspector', async () => {
    const getCompactionLive = vi.fn(async () => ({
      live: {
        seq: 1,
        active: true,
        status: 'running',
        model: 'test-model',
        started_at_ms: Date.now(),
        elapsed_ms: 1000,
        stage: 'writing',
        queued: false,
        retry: null,
        attempt: 1,
        quality_retry_reason: null,
        input: null,
        thinking_text: '',
        thinking_chars: 0,
        thinking_truncated: false,
        output_text: 'Drafting from bottom line',
        output_chars: 25,
        output_truncated: false,
        words: 4,
        tokens_after: null,
        compacted_message_count: null,
        error: null,
      },
    }));
    stubs.getCompactionLive = getCompactionLive;
    try {
      await act(async () =>
        root.render(
          <SessionPane
            api={api}
            socket={socket}
            server={{ id: 'srv', name: 'Local', baseUrl: 'http://127.0.0.1:1', token: '', kind: 'direct' }}
            sessionId="s1"
            record={record}
            models={[]}
            connection="open"
            onOpenMenu={() => undefined}
            onSessionChanged={() => undefined}
            desktopTabs
          />,
        ),
      );
      await startCompaction();
      const lineBtn = host.querySelector<HTMLButtonElement>('[data-testid="activity-line"] button[aria-label="Inspect live compaction"]');
      expect(lineBtn).not.toBeNull();
      expect(lineBtn?.textContent).toContain('Compacting context…');
      await act(async () => lineBtn!.click());
      expect(getCompactionLive).toHaveBeenCalledWith('s1');
      expect(document.body.textContent).toContain('Drafting from bottom line');
    } finally {
      delete stubs.getCompactionLive;
    }
  });
});
