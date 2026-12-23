// @vitest-environment happy-dom
// A background Bot Context update shows in the Bot Overview only.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { BotView } from '../../api/bots';
import type { ApiClient } from '../../api/http';
import type { ServerMessage, SessionRecord } from '../../api/types';
import type { MahcodeSocket } from '../../api/ws';
import { SessionPane } from './SessionPane';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let server: Record<string, unknown>;
let listeners: ((message: ServerMessage) => void)[];

const context = (over: Record<string, unknown> = {}) => ({
  enabled: true,
  building: false,
  version: 1,
  updated_at: Date.now() - 180_000,
  last_attempt_at: null,
  last_error: null,
  last_failed_at: null,
  read_messages: null,
  total_messages: null,
  updating: false,
  pending_messages: 0,
  rendered: '',
  rendered_chars: 0,
  budget_chars: 4000,
  items: [],
  ...over,
});

const stubs: Record<string, unknown> = {
  listMessages: async () => [],
  getSession: async () => null,
  listProcesses: async () => [],
  listSessionProcesses: async () => [],
  listTerminals: async () => [],
  getQuota: async () => null,
  workspaceClient: () => ({ request: async (_: string, path: string) => (path.endsWith('/context') ? server : []) }),
};
// Whatever else the pane or the overview asks for comes back empty.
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
} as unknown as MahcodeSocket;

const record: SessionRecord = {
  id: 's1',
  project_id: 'p1',
  parent_session_id: null,
  agent: 'coder',
  title: 'Helper Bot',
  status: 'idle',
  created_at: '2026-12-23T00:00:00Z',
  updated_at: '2026-12-23T00:00:00Z',
};
const bot = {
  id: 'b1',
  session_id: 's1',
  name: 'Helper Bot',
  status: 'idle',
  compacting: false,
  context_enabled: true,
  keep_recent_turns: 3,
  icon: 'avatar:1',
} as unknown as BotView;

let host: HTMLDivElement;
let root: Root;

beforeEach(() => {
  server = context();
  listeners = [];
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(async () => {
  await act(async () => root.unmount());
  host.remove();
  vi.unstubAllGlobals();
});

const settle = () => act(async () => new Promise((resolve) => setTimeout(resolve, 30)));

async function emit(event: Record<string, unknown>) {
  const message = { kind: 'event', session_id: 's1', bot_id: 'b1', trigger: 'idle', ...event } as unknown as ServerMessage;
  await act(async () => listeners.forEach((listener) => listener(message)));
  await settle();
}

const composer = () => host.querySelector('textarea')!;
const card = () => document.querySelector('[data-testid="bot-context-update-card"]');

describe('SessionPane during a Bot Context update', () => {
  it('shows it in the overview only and leaves the composer usable', async () => {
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
          bot={bot}
          botActions={{ onUpdateBot: vi.fn(), onCompactBot: vi.fn(), onDeleteBot: vi.fn() }}
        />,
      ),
    );
    await settle();

    server = context({ updating: true });
    await emit({ type: 'bot_context_update_started' });
    await emit({ type: 'bot_context_progress', stage: 'verifying', chunk: 8, chunks: 9 });
    // Overview closed: nothing anywhere.
    expect(document.body.textContent).not.toContain('Updating Bot Context');
    expect(document.querySelector('[data-testid="compaction-progress-card"]')).toBeNull();
    expect(composer().disabled).toBe(false);

    const open = host.querySelector<HTMLButtonElement>('button[aria-label*="verview"]')!;
    await act(async () => open.click());
    await settle();
    expect(card()?.getAttribute('data-state')).toBe('running');
    expect(card()?.textContent).toContain('Verifying');
    expect(card()?.textContent).toContain('part 8 of 9');
    expect(host.contains(card()) && card()!.closest('form') !== null).toBe(false);
    const row = () => document.querySelector('[aria-label="Open Bot Context"]')!.textContent;
    expect(row()).toContain('0 active items · updated 3m ago');
    expect(row()).not.toContain('Verifying');

    server = context({ last_error: 'model refused' });
    await emit({ type: 'bot_context_update_finished', ok: false, error: 'model refused' });
    expect(card()?.getAttribute('data-state')).toBe('failed');
    expect(row()).toContain('model refused');
    expect(document.querySelector('[data-testid="compaction-progress-card"]')).toBeNull();
    expect(composer().disabled).toBe(false);
  });
});
