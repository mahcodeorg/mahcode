// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ApiClient } from '../../../api/http';
import type { TelegramStatus } from '../../../api/telegram';
import { TelegramSection, TelegramView } from './TelegramSection';

const BOT = { name: 'My Mahcode', username: 'my_mahcode_bot' };

function status(extra: Partial<TelegramStatus> = {}): TelegramStatus {
  return { state: 'not_connected', enabled: false, can_manage: true, bot: null, accounts: [], link: null, error: null, ...extra };
}

const unlinked = status({
  state: 'connected',
  enabled: true,
  bot: BOT,
  link: { url: 'https://t.me/my_mahcode_bot?start=abc', expires_at: Date.now() / 1000 + 600, qr: ['10', '01'] },
});

const linked = status({
  state: 'linked',
  enabled: true,
  bot: BOT,
  accounts: [{ user_id: '7', name: 'Ada', username: 'ada', linked_at: 0 }],
});

const view = (value: TelegramStatus) =>
  renderToStaticMarkup(<TelegramView status={value} busy={false} failure={null} notice={null} onAction={vi.fn()} />);

describe('TelegramView states', () => {
  it('not connected: steps, BotFather link and a password field', () => {
    const html = view(status());
    expect(html).toContain('/newbot');
    expect(html).toContain('href="https://t.me/BotFather"');
    expect(html).toContain('type="password"');
    expect(html).toContain('Connect');
    expect(html).not.toContain('Disconnect');
  });

  it('connecting: names the bot and waits', () => {
    const html = view(status({ state: 'connecting', enabled: true, bot: BOT }));
    expect(html).toContain('@my_mahcode_bot');
    expect(html).toContain('Connecting to Telegram');
    expect(html).not.toContain('Open in Telegram');
  });

  it('connected but not linked: deep link and QR code', () => {
    const html = view(unlinked);
    expect(html).toContain('href="https://t.me/my_mahcode_bot?start=abc"');
    expect(html).toContain('QR code');
    expect(html).toContain('New code');
    expect(html).toContain('Disconnect');
  });

  it('an expired code offers only a new one', () => {
    const html = view({ ...unlinked, link: null });
    expect(html).not.toContain('Open in Telegram');
    expect(html).toContain('expired');
    expect(html).toContain('New code');
  });

  it('linked: account, test, unlink, switch and disconnect', () => {
    const html = view(linked);
    for (const text of ['Ada', '@ada', 'Send test message', 'Unlink', 'role="switch"', 'Disconnect']) {
      expect(html).toContain(text);
    }
  });

  it('error: plain words, and a token field only when the token was rejected', () => {
    const base = status({ state: 'error', enabled: true, bot: BOT });
    const conflict = view({ ...base, error: { code: 'conflict', message: 'Another program is receiving.' } });
    expect(conflict).toContain('Another program is receiving.');
    expect(conflict).not.toContain('type="password"');
    const revoked = view({ ...base, error: { code: 'token_rejected', message: 'Token revoked.' } });
    expect(revoked).toContain('Replace token');
    expect(revoked).toContain('type="password"');
  });

  it('over the relay: no token field, code or disconnect', () => {
    expect(view(status({ can_manage: false }))).not.toContain('type="password"');
    const html = view({ ...unlinked, can_manage: false, link: null });
    expect(html).not.toContain('New code');
    expect(html).not.toContain('>Disconnect<');
    expect(view({ ...linked, can_manage: false })).toContain('Unlink');
  });
});

describe('TelegramSection', () => {
  let host: HTMLDivElement;
  let root: Root;

  beforeEach(() => {
    (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
    vi.useFakeTimers();
    host = document.createElement('div');
    document.body.append(host);
    root = createRoot(host);
  });

  afterEach(async () => {
    await act(async () => root.unmount());
    host.remove();
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  function fakeApi(current: { value: TelegramStatus }) {
    const request = vi.fn(async (_method: string, path: string) => {
      if (path.endsWith('disconnect')) current.value = status();
      return current.value;
    });
    return { api: { workspaceClient: () => ({ request }) } as unknown as ApiClient, request };
  }

  const button = (label: string) =>
    [...host.querySelectorAll('button')].find((b) => b.textContent === label)!;

  it('updates by itself once the account is linked', async () => {
    const current = { value: unlinked };
    const { api } = fakeApi(current);
    await act(async () => root.render(<TelegramSection api={api} />));
    expect(host.textContent).toContain('Open in Telegram');
    current.value = linked;
    await act(async () => vi.advanceTimersByTimeAsync(2_100));
    expect(host.textContent).toContain('Send test message');
  });

  it('asks before disconnecting', async () => {
    const { api, request } = fakeApi({ value: linked });
    const confirm = vi.fn(() => false);
    window.confirm = confirm;
    await act(async () => root.render(<TelegramSection api={api} />));
    await act(async () => button('Disconnect').click());
    expect(request.mock.calls.every(([method]) => method === 'GET')).toBe(true);
    confirm.mockReturnValue(true);
    await act(async () => button('Disconnect').click());
    expect(host.textContent).toContain('Connect a bot');
  });
});
