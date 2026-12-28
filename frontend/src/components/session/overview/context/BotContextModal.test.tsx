// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { BotContext, BotContextChange, BotContextItem } from '../../../../api/botContext';
import { ApiError } from '../../../../api/errors';
import type { ApiClient } from '../../../../api/http';
import type { ServerMessage } from '../../../../api/types';
import type { MahcodeSocket } from '../../../../api/ws';
import { useBotContext } from '../../../../session/useBotContext';
import { BotContextModal } from './BotContextModal';
import { BotContextRow } from './BotContextRow';
import { UNDO_CONFLICT } from './ContextHistory';

const item = (over: Partial<BotContextItem>): BotContextItem => ({
  id: 'i1',
  section: 'focus',
  text: 'Ship 1.6',
  status: 'active',
  pinned: false,
  edited_by: 'bot',
  source_message_id: null,
  source_quote: 'we ship 1.6 next',
  created_at: 1,
  updated_at: 1,
  confirmed_at: null,
  ...over,
});

const context = (over: Partial<BotContext> = {}): BotContext => ({
  enabled: true,
  building: false,
  last_failed_at: null,
  read_messages: null,
  total_messages: null,
  version: 1,
  updated_at: Date.now() - 60_000,
  last_attempt_at: null,
  last_error: null,
  updating: false,
  pending_messages: 3,
  rendered: '## Focus\n- Ship 1.6',
  rendered_chars: 19,
  budget_chars: 4000,
  items: [item({}), item({ id: 'i2', text: 'Old thing', status: 'done' })],
  ...over,
});

const change: BotContextChange = {
  id: 'c1',
  item_id: 'i1',
  action: 'update',
  actor: 'bot',
  trigger: 'limit',
  before: item({ text: 'Ship 1.5' }),
  after: item({}),
  quote: null,
  created_at: Date.now(),
  undone: false,
};

let server: BotContext;
let listeners: ((message: ServerMessage) => void)[];
const calls: { method: string; path: string; body?: unknown }[] = [];
let fail: Record<string, ApiError>;

const request = async (method: string, path: string, body?: unknown) => {
  calls.push({ method, path, body });
  const error = fail[`${method} ${path}`];
  if (error) throw error;
  if (path.includes('/changes?')) return { changes: [change] };
  if (method === 'GET') return server;
  return {};
};
const api = { workspaceClient: () => ({ request }) } as unknown as ApiClient;
const socket = {
  onMessage: (listener: (message: ServerMessage) => void) => {
    listeners.push(listener);
    return () => listeners.splice(listeners.indexOf(listener), 1);
  },
  onState: () => () => undefined,
  onResume: () => () => undefined,
} as unknown as MahcodeSocket;

const onClose = vi.fn();
function Harness() {
  const handle = useBotContext(api, socket, 'b1');
  return (
    <>
      <BotContextRow context={handle} />
      <BotContextModal api={api} botName="Rel" context={handle} onClose={onClose} />
    </>
  );
}

let root: Root;
const text = () => document.body.textContent ?? '';
const buttons = () => [...document.querySelectorAll('button')];
function button(label: string): HTMLButtonElement {
  const match = buttons().find((b) => b.getAttribute('aria-label') === label || b.textContent?.trim() === label);
  if (!match) throw new Error(`no button "${label}"`);
  return match;
}
const tap = (el: Element) => act(async () => (el as HTMLElement).click());
const expand = (label: string) => tap(buttons().find((b) => b.textContent?.startsWith(label))!);
async function type(value: string) {
  const area = document.querySelector('textarea')!;
  const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!;
  await act(async () => {
    setter.call(area, value);
    area.dispatchEvent(new Event('input', { bubbles: true }));
  });
}
const emit = (message: object) =>
  act(async () => {
    for (const listener of [...listeners]) listener({ kind: 'event', session_id: 's', bot_id: 'b1', ...message } as ServerMessage);
  });

async function mount(data: BotContext = context()) {
  server = data;
  await act(async () => root.render(<Harness />));
}

beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  listeners = [];
  calls.length = 0;
  fail = {};
  onClose.mockReset();
  root = createRoot(document.body.appendChild(document.createElement('div')));
});

afterEach(async () => {
  await act(async () => root.unmount());
  document.body.innerHTML = '';
  vi.unstubAllGlobals();
});

describe('Bot Context viewer', () => {
  it('shows active items, their source, and done items collapsed', async () => {
    await mount();
    expect(text()).toContain('1 active item');
    expect(text()).toContain('3 new messages not processed yet');
    expect(text()).not.toContain('Old thing');
    await expand('Ship 1.6');
    expect(text()).toContain('we ship 1.6 next');
    expect(text()).toContain('Never confirmed');
    await expand('Done (1)');
    expect(text()).toContain('Old thing');
  });

  it('lists archived items apart from done and outdated, with restore', async () => {
    await mount(context({ items: [item({ id: 'a1', text: 'No room for this', status: 'archived' })] }));
    expect(text()).not.toContain('Done (');
    await expand('Archived (1)');
    await expand('No room for this');
    await tap(button('Restore'));
    expect(calls.filter((c) => c.method === 'PATCH').map((c) => c.body)).toEqual([{ status: 'active' }]);
  });

  it('shows exactly what the bot sees against the budget', async () => {
    await mount();
    await tap(button('What the bot sees'));
    expect(document.querySelector('pre')!.textContent).toBe('## Focus\n- Ship 1.6');
    expect(text()).toContain('19 of 4,000 characters');
  });

  it('does not claim the bot sees a page that is still being built', async () => {
    await mount(context({ building: true }));
    expect(text()).toContain('history for the first time');
    await tap(button('What the bot sees'));
    expect(text()).toContain('The page so far');
    expect(text()).toContain('does not see this yet');
  });

  it('has empty, error and never-updated states', async () => {
    fail['GET /api/bots/b1/context'] = new ApiError('500 nope', 500);
    await mount();
    expect(text()).toContain('500 nope');
    fail = {};
    server = context({ items: [], updated_at: null, pending_messages: 0 });
    await tap(button('Retry'));
    expect(text()).toContain('never updated');
    expect(text()).toContain('Nothing here yet.');
  });

  it('keeps an edit in progress across a refresh and sends only what changed', async () => {
    await mount();
    await expand('Ship 1.6');
    await tap(button('Edit'));
    await type('Ship 1.6 on Friday');
    server = context({ version: 2, items: [item({ text: 'Ship 1.7', updated_at: 2 })] });
    await emit({ type: 'bot_context_changed', version: 2 });
    expect(document.querySelector('textarea')!.value).toBe('Ship 1.6 on Friday');
    expect(text()).toContain('changed while you were editing');
    await tap(button('Close'));
    expect(onClose).not.toHaveBeenCalled();
    await tap(button('Keep editing'));
    await tap(button('Save'));
    expect(calls).toContainEqual({
      method: 'PATCH',
      path: '/api/bots/b1/context/items/i1',
      body: { text: 'Ship 1.6 on Friday' },
    });
    expect(document.querySelector('textarea')).toBeNull();
  });

  it('adds, pins, marks done, and deletes only after confirmation', async () => {
    await mount();
    await tap(button('Add item'));
    await type('New fact');
    await tap(buttons().find((b) => b.type === 'submit')!);
    expect(calls).toContainEqual({
      method: 'POST',
      path: '/api/bots/b1/context/items',
      body: { section: 'focus', text: 'New fact', pinned: true },
    });
    await expand('Ship 1.6');
    await tap(button('Pin'));
    await tap(button('Mark done'));
    expect(calls.filter((c) => c.method === 'PATCH').map((c) => c.body)).toEqual([{ pinned: true }, { status: 'done' }]);
    await tap(button('Delete'));
    expect(calls.some((c) => c.method === 'DELETE')).toBe(false);
    await tap(button('Confirm delete'));
    expect(calls.some((c) => c.method === 'DELETE')).toBe(true);
  });

  it('lists history and explains a conflicting undo', async () => {
    fail['POST /api/bots/b1/context/changes/c1/undo'] = new ApiError('409', 409);
    await mount();
    await tap(button('History'));
    expect(text()).toContain('Updated by the bot · update before compaction');
    await expand('Updated by the bot');
    expect(text()).toContain('Ship 1.5');
    await tap(button('Undo'));
    expect(text()).toContain(UNDO_CONFLICT);
  });

  it('updates now and follows the progress events until finished', async () => {
    await mount();
    server = context({ updating: true });
    await tap(button('Update now'));
    expect(calls).toContainEqual({ method: 'POST', path: '/api/bots/b1/context/update', body: undefined });
    await emit({ type: 'bot_context_progress', trigger: 'manual', stage: 'verifying', chunk: 1, chunks: 3 });
    expect(text()).toContain('Verifying · part 1 of 3');
    expect(button('Update now').disabled).toBe(true);
    server = context({ updating: false, last_error: 'model refused' });
    await emit({ type: 'bot_context_update_finished', ok: false });
    expect(text()).not.toContain('Verifying');
    expect(text()).toContain('model refused');
  });

  it('shows the time of the failure, not of the latest attempt', async () => {
    await mount(context({ last_error: 'model refused', last_failed_at: Date.now() - 7 * 3_600_000, last_attempt_at: Date.now() }));
    expect(text()).toContain('Last update failed 7h');
  });

  it('shows an old failure quietly while the next attempt runs', async () => {
    await mount(context({ updating: true, last_error: 'model refused', last_failed_at: Date.now() - 60_000 }));
    expect(text()).toContain('Previous attempt failed, trying again');
    expect(text()).not.toContain('Last update failed');
    expect(text()).not.toContain('model refused');
  });

  it('says how much of the history the first reading covered, and shows its retries', async () => {
    await mount(context({ building: true, updating: true, read_messages: 40, total_messages: 120 }));
    expect(text()).toContain('Read 40 of 120 messages (33%)');
    await emit({
      type: 'bot_context_progress',
      trigger: 'manual',
      stage: 'extracting',
      chunk: 1,
      chunks: 1,
      retry: { attempt: 3, max_retries: 10, retry_in_seconds: 5, error: 'overloaded' },
    });
    expect(text()).toContain('Retrying 3 of 10 in 5s');
  });

  it('ignores another bot and does not poll', async () => {
    await mount();
    const before = calls.length;
    await emit({ type: 'bot_context_changed', bot_id: 'other', version: 9 });
    expect(calls.length).toBe(before);
  });
});
