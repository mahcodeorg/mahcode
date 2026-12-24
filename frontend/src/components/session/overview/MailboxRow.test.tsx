// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { BotView } from '../../../api/bots';
import { ApiError } from '../../../api/errors';
import type { ApiClient } from '../../../api/http';
import type { Mailbox, MailboxInfo } from '../../../api/mailbox';
import type { ServerMessage } from '../../../api/types';
import type { MahcodeSocket } from '../../../api/ws';
import type { SessionMcp } from '../../../session/useSessionMcp';
import { BotOverview } from './BotOverview';
import { BotSettingsForm } from './BotSettingsModal';
import { MailboxRow } from './MailboxRow';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const NOW = new Date(2026, 11, 24, 16, 0).getTime();
const mailbox: Mailbox = {
  enabled: true,
  file: 'docs/MAILBOX.md',
  branch: 'origin/main',
  instructions: '',
  last_checked_at: NOW - 3 * 60_000,
  last_error: null,
  last_change: { author: 'Evgen', at: new Date(2026, 11, 24, 15, 20).getTime() },
  waiting: false,
  checking: false,
};
const info = (patch: Partial<Mailbox> | null = {}): MailboxInfo => ({
  mailbox: patch && { ...mailbox, ...patch },
  email: 'me@example.com',
  suggested_file: null,
});

let cleanup: (() => void)[] = [];
beforeEach(() => vi.useFakeTimers({ now: NOW }));
afterEach(() => {
  for (const done of cleanup) done();
  cleanup = [];
  vi.useRealTimers();
});

/** A daemon whose mailbox a test can change, and the socket that tells of it. */
function daemon(initial: MailboxInfo) {
  const state = { info: initial };
  const request = vi.fn(async (method: string, ..._rest: unknown[]) =>
    method === 'POST' ? { summary: 'Nothing new.', info: state.info } : state.info,
  );
  const api = { workspaceClient: () => ({ request }), listAutomations: async () => [] } as unknown as ApiClient;
  const messages = new Set<(message: ServerMessage) => void>();
  const states = new Set<(state: string) => void>();
  const resumes = new Set<() => void>();
  const add = <T,>(set: Set<T>, value: T) => (set.add(value), () => set.delete(value));
  const socket = {
    onMessage: (l: (message: ServerMessage) => void) => add(messages, l),
    onState: (l: (state: string) => void) => add(states, l),
    onResume: (l: () => void) => add(resumes, l),
  } as unknown as MahcodeSocket;
  const emit = (botId: string) =>
    act(async () => messages.forEach((l) => l({ kind: 'event', type: 'mailbox_changed', bot_id: botId } as ServerMessage)));
  const reconnect = () => act(async () => states.forEach((l) => l('open')));
  const resume = () => act(async () => resumes.forEach((l) => l()));
  return { state, request, api, socket, emit, reconnect, resume };
}

async function mount(node: React.ReactNode) {
  const container = document.createElement('div');
  document.body.appendChild(container);
  const root = createRoot(container);
  cleanup.push(() => {
    act(() => root.unmount());
    container.remove();
  });
  await act(async () => root.render(node));
  const row = () => container.querySelector('section[aria-label="Agent mailbox"]');
  const text = () => row()?.querySelector('button')?.textContent ?? '';
  const check = () => container.querySelector('[aria-label="Check mailbox now"]') as HTMLButtonElement;
  return { container, row, text, check };
}

async function row(initial: MailboxInfo, onOpen = vi.fn()) {
  const d = daemon(initial);
  const view = await mount(<MailboxRow api={d.api} socket={d.socket} botId="b1" onOpen={onOpen} />);
  return { ...d, ...view, onOpen };
}

describe('Agent mailbox in the overview', () => {
  it('is hidden without a mailbox, when it is off, and on daemons without one', async () => {
    expect((await row(info(null))).row()).toBeNull();
    expect((await row(info({ enabled: false }))).row()).toBeNull();
    const d = daemon(info());
    d.request.mockRejectedValue(new ApiError('not found', 404));
    expect((await mount(<MailboxRow api={d.api} botId="b1" />)).row()).toBeNull();
  });

  it('shows the last check, keeps it current, and names the last change', async () => {
    const view = await row(info());
    expect(view.text()).toContain('Working. Checked 3m ago · Last from Evgen, ');
    expect(view.text()).toMatch(/(15:20|3:20)/);
    await act(async () => vi.advanceTimersByTimeAsync(120_000));
    expect(view.text()).toContain('Checked 5m ago');
  });

  it.each([
    [{ checking: true }, 'Checking now…'],
    [{ waiting: true }, 'Waiting for bot · checked 3m ago'],
    [{ last_error: 'fatal: repository not found' }, 'Failed 3m ago: fatal: repository not found'],
    [{ last_checked_at: null, last_change: null }, 'Not checked yet'],
  ])('shows %o as “%s”', async (patch, expected) => {
    const view = await row(info(patch));
    expect(view.text()).toContain(expected);
    expect(view.row()!.querySelector('button')!.title).toContain(expected);
  });

  it('marks a failure with more than colour and keeps the full text', async () => {
    const error = 'x'.repeat(300);
    const view = await row(info({ last_error: error }));
    expect(view.row()!.querySelector('.lucide-triangle-alert')).not.toBeNull();
    expect(view.row()!.querySelector('button')!.title).toContain(error);
    expect(view.text()).not.toContain('Evgen');
  });

  it('follows its own events, reconnects and resume, and asks nothing otherwise', async () => {
    const view = await row(info(null));
    expect(view.request).toHaveBeenCalledTimes(1);
    await act(async () => vi.advanceTimersByTimeAsync(10 * 60_000));
    await view.emit('other-bot');
    expect(view.request).toHaveBeenCalledTimes(1);

    view.state.info = info();
    await view.emit('b1');
    expect(view.row()).not.toBeNull();
    view.state.info = info({ waiting: true });
    await view.reconnect();
    expect(view.text()).toContain('Waiting for bot');
    view.state.info = info({ enabled: false });
    await view.resume();
    expect(view.row()).toBeNull();
  });

  it('checks now with progress, shows the result briefly, then the status again', async () => {
    const view = await row(info());
    let finish: (value: unknown) => void = () => {};
    view.request.mockImplementationOnce(() => new Promise<MailboxInfo>((resolve) => (finish = resolve as (value: unknown) => void)));
    await act(async () => view.check().click());
    expect(view.check().disabled).toBe(true);
    expect(view.text()).toContain('Checking now…');
    await act(async () => finish({ summary: 'Sent 1 new commit(s) to the chat.', info: info() }));
    expect(view.request).toHaveBeenLastCalledWith('POST', '/api/bots/b1/mailbox/check', undefined, expect.any(Number));
    expect(view.text()).toContain('Sent 1 new commit(s) to the chat.');
    expect(view.row()!.querySelector('[role="status"]')!.textContent).toBe('Sent 1 new commit(s) to the chat.');
    expect(view.onOpen).not.toHaveBeenCalled();
    await act(async () => vi.advanceTimersByTimeAsync(5_000));
    expect(view.text()).toContain('Checked 3m ago');
  });

  it('says when the check could not be requested', async () => {
    const view = await row(info());
    view.request.mockRejectedValueOnce(new Error('daemon unreachable'));
    await act(async () => view.check().click());
    expect(view.text()).toContain('daemon unreachable');
  });

  it('opens Bot settings on the Agent mailbox tab from the overview', async () => {
    const d = daemon(info());
    const onOpenSettings = vi.fn();
    const bot = { id: 'b1', name: 'Ops', icon: 'shield', session_id: 's1', status: 'idle', keep_recent_turns: 3 } as BotView;
    const mcp: SessionMcp = { data: [], loading: false, error: null, reload: vi.fn(), refresh: vi.fn() };
    const view = await mount(
      <BotOverview
        api={d.api}
        socket={d.socket}
        bot={bot}
        mcp={mcp}
        mode="floating"
        managedSessions={[]}
        actions={{ onUpdateBot: vi.fn(), onCompactBot: vi.fn(), onDeleteBot: vi.fn() }}
        onOpenSettings={onOpenSettings}
      />,
    );
    await act(async () => view.row()!.querySelector('button')!.click());
    expect(onOpenSettings).toHaveBeenCalledWith('mailbox');
    const order = [...view.container.querySelectorAll('section[aria-label]')].map((s) => s.getAttribute('aria-label'));
    expect(order.indexOf('Agent mailbox')).toBe(order.indexOf('Bot schedules') + 1);
  });

  it('keeps the settings page in step without dropping unsaved edits', async () => {
    const d = daemon(info());
    const view = await mount(
      <BotSettingsForm
        bot={{ name: 'Ops', icon: 'avatar:3', instructions: '', keep_recent_turns: 3 } as BotView}
        models={[]}
        api={d.api}
        socket={d.socket}
        botId="b1"
        initialTab="mailbox"
        onSave={vi.fn()}
        onClose={vi.fn()}
      />,
    );
    const field = <T extends HTMLElement>(id: string) => view.container.ownerDocument.querySelector(id) as T;
    const branch = () => field<HTMLInputElement>('#bot-mailbox-branch');
    await act(async () => field<HTMLInputElement>('#bot-mailbox-enabled').click());
    expect(field<HTMLInputElement>('#bot-mailbox-enabled').checked).toBe(false);

    d.state.info = info({ branch: 'origin/talk', last_error: 'no route to host' });
    await d.emit('b1');
    expect(document.body.textContent).toContain('no route to host');
    expect(branch().value).toBe('origin/talk');
    expect(field<HTMLInputElement>('#bot-mailbox-enabled').checked).toBe(false);
  });
});
