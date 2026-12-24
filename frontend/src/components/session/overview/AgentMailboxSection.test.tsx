// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ApiError } from '../../../api/errors';
import type { ApiClient } from '../../../api/http';
import type { Mailbox, MailboxInfo } from '../../../api/mailbox';
import { BotSettingsForm, type BotSettingsBot } from './BotSettingsModal';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const bot: BotSettingsBot = {
  name: 'Ops',
  icon: 'avatar:3',
  instructions: '',
  compactor_model: null,
  auto_compact_tokens: 200_000,
  auto_compact_on_idle: false,
  keep_recent_turns: 3,
};

const saved: Mailbox = {
  enabled: true,
  file: 'docs/MAILBOX.md',
  branch: 'origin/main',
  instructions: '',
  last_checked_at: 1_800_000_000_000,
  last_error: null,
  last_change: { author: 'Varg Agent', at: 1_800_000_000_000 },
  waiting: false,
};

const fresh: MailboxInfo = { mailbox: null, email: 'me@example.com', suggested_file: 'docs/MAILBOX.md' };

let cleanup = () => {};
afterEach(() => cleanup());

async function open(request: ReturnType<typeof vi.fn>) {
  const api = { workspaceClient: () => ({ request }), listAutomations: async () => [] } as unknown as ApiClient;
  const onSave = vi.fn();
  const onClose = vi.fn();
  const container = document.createElement('div');
  document.body.appendChild(container);
  const root = createRoot(container);
  cleanup = () => {
    act(() => root.unmount());
    container.remove();
  };
  await act(async () => {
    root.render(
      <BotSettingsForm bot={bot} models={[]} api={api} botId="b1" initialTab="mailbox" onSave={onSave} onClose={onClose} />,
    );
  });
  const find = <T extends Element>(selector: string) => document.body.querySelector(selector) as T;
  const button = (text: string) =>
    [...document.body.querySelectorAll('button')].find((b) => b.textContent?.trim() === text) as HTMLButtonElement;
  const submit = () =>
    act(async () => {
      find<HTMLFormElement>('form').dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
    });
  return { find, button, submit, onSave, onClose };
}

describe('Agent mailbox settings', () => {
  it('suggests the file, stays off until asked and saves with the Save button', async () => {
    const request = vi.fn(async (method: string) => (method === 'GET' ? fresh : { ...fresh, mailbox: saved }));
    const { find, button, submit, onSave, onClose } = await open(request);

    expect(find<HTMLInputElement>('#bot-mailbox-file').value).toBe('docs/MAILBOX.md');
    expect(find<HTMLInputElement>('#bot-mailbox-enabled').checked).toBe(false);
    expect(document.body.textContent).toContain('me@example.com');
    expect(button('Save settings')).toBeUndefined();

    await act(async () => find<HTMLInputElement>('#bot-mailbox-enabled').click());
    await submit();

    expect(request).toHaveBeenLastCalledWith(
      'PUT',
      '/api/bots/b1/mailbox',
      { enabled: true, file: 'docs/MAILBOX.md', instructions: '' },
      expect.any(Number),
    );
    // Only the mailbox changed: the bot itself is not patched.
    expect(onSave).not.toHaveBeenCalled();
    expect(onClose).toHaveBeenCalled();
  });

  it('explains a missing file', async () => {
    await open(vi.fn(async () => ({ ...fresh, suggested_file: null })));
    expect(document.body.textContent).toContain('No MAILBOX.md is tracked in this project');
  });

  it('shows status and the current error, and says what Check now found', async () => {
    const mailbox = { ...saved, last_error: 'Could not resolve host: example.invalid' };
    const request = vi.fn(async (method: string) =>
      method === 'GET' ? { ...fresh, mailbox } : { summary: 'Nothing new.', info: { ...fresh, mailbox: saved } },
    );
    const { button } = await open(request);

    expect(document.body.textContent).toContain('Varg Agent');
    expect(document.body.textContent).toContain('Could not resolve host');
    await act(async () => button('Check now').click());
    expect(request).toHaveBeenLastCalledWith('POST', '/api/bots/b1/mailbox/check', undefined, expect.any(Number));
    expect(document.body.textContent).toContain('Nothing new.');
    expect(document.body.textContent).not.toContain('Could not resolve host');
  });

  it('names the bot that has the file and offers to move it', async () => {
    const taken = '`docs/MAILBOX.md` is already the mailbox of the bot "Fox"';
    const request = vi.fn(async (method: string, _path: string, body?: { take_over?: boolean }) => {
      if (method === 'GET') return fresh;
      if (body?.take_over) return { ...fresh, mailbox: saved };
      throw new ApiError('409', 409, 'mailbox_in_use', taken);
    });
    const { find, button, submit, onClose } = await open(request);

    await act(async () => find<HTMLInputElement>('#bot-mailbox-enabled').click());
    await submit();
    expect(document.body.textContent).toContain('bot "Fox"');
    expect(onClose).not.toHaveBeenCalled();
    await act(async () => button('Move it to this bot').click());
    await submit();
    expect(onClose).toHaveBeenCalled();
  });

  it('hides the page on a daemon without mailboxes', async () => {
    await open(vi.fn(async () => Promise.reject(new ApiError('404', 404))));
    expect(document.body.querySelector('nav')?.textContent).not.toContain('Agent mailbox');
  });
});
