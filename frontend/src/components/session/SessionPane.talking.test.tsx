// @vitest-environment happy-dom
// A 3D character's mouth follows the streamed reply without the pane
// re-rendering for each chunk.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { BotView } from '../../api/bots';
import type { ApiClient } from '../../api/http';
import type { ServerMessage, SessionRecord } from '../../api/types';
import type { MahcodeSocket } from '../../api/ws';
import { forgetModels } from '../avatar3d/useCharacterViewer';
import { SessionPane } from './SessionPane';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const setTalking = vi.fn();
let paneRenders = 0;

vi.mock('../avatar3d/viewer/viewer', () => ({
  createViewer: () => ({
    load: async () => undefined,
    setMood: () => undefined,
    setTalking,
    setHeld: () => undefined,
    resize: () => undefined,
    setActive: () => undefined,
    lookAt: () => undefined,
    readAlpha: () => null,
    dispose: () => undefined,
  }),
}));
// The pane calls this hook once per render.
vi.mock('../avatar3d/useCharacter3d', async (original) => {
  const real = await original<typeof import('../avatar3d/useCharacter3d')>();
  return {
    ...real,
    useCharacter3d: (options: Parameters<typeof real.useCharacter3d>[0]) => {
      paneRenders += 1;
      return real.useCharacter3d(options);
    },
  };
});

let listeners: ((message: ServerMessage) => void)[] = [];
const record = {
  id: 's1',
  project_id: 'p1',
  parent_session_id: null,
  agent: 'coder',
  title: 'Dinners',
  status: 'idle',
  created_at: '2026-12-26T00:00:00Z',
  updated_at: '2026-12-26T00:00:00Z',
} as SessionRecord;
const bot = {
  id: 'b1',
  kind: 'personal',
  icon: '3d:haru',
  name: 'Dinners',
  session_id: 's1',
  attention: null,
  unread: false,
} as unknown as BotView;

const stubs: Record<string, unknown> = {
  listMessages: async () => [],
  listMessagesPage: async () => ({ messages: [], hasMore: false }),
  getSession: async () => record,
  listProcesses: async () => [],
  listSessionProcesses: async () => [],
  listTerminals: async () => [],
  getQuota: async () => null,
  getCharacterModel: async () => new ArrayBuffer(8),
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
  send: () => true,
  subscribe: () => undefined,
  watch: () => () => undefined,
} as unknown as MahcodeSocket;

let host: HTMLDivElement;
let root: Root;

const wait = (ms: number) => act(async () => void (await vi.advanceTimersByTimeAsync(ms)));
const emit = async (body: Record<string, unknown>) => {
  await act(async () => {
    for (const listener of [...listeners]) listener({ kind: 'event', session_id: 's1', ...body } as ServerMessage);
  });
  // Text chunks are applied once per animation frame.
  await wait(40);
};
const delta = (text: string) => emit({ type: 'token_delta', message_id: 'm1', delta: text });

beforeEach(async () => {
  listeners = [];
  paneRenders = 0;
  setTalking.mockClear();
  forgetModels();
  Object.defineProperty(HTMLElement.prototype, 'clientWidth', { configurable: true, get: () => 1200 });
  Object.defineProperty(HTMLElement.prototype, 'clientHeight', { configurable: true, get: () => 800 });
  Object.defineProperty(HTMLElement.prototype, 'offsetHeight', { configurable: true, get: () => 700 });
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
        bot={bot}
        models={[]}
        connection="open"
        onOpenMenu={() => undefined}
        onSessionChanged={() => undefined}
      />,
    ),
  );
  await wait(10_000);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.useRealTimers();
});

describe('the 3D character during a streamed reply', () => {
  it('talks while it streams, without re-rendering the pane, and stops after', async () => {
    expect(host.querySelector('[data-character-status="live"]')).not.toBeNull();
    await emit({ type: 'session_status_changed', status: 'running' });
    await delta('Here is');
    const renders = paneRenders;
    for (const chunk of [' a week', ' from', ' your', ' list.']) await delta(chunk);
    expect(setTalking.mock.calls).toEqual([[true]]);
    expect(paneRenders).toBe(renders);
    expect(host.textContent).toContain('Here is a week from your list.');

    await emit({ type: 'session_status_changed', status: 'idle' });
    expect(setTalking).toHaveBeenLastCalledWith(false);
  });
});
