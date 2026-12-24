// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ApiClient } from '../../api/http';
import type { PersonalTelegramBot, PersonalTelegramStatus } from '../../api/telegramPersonal';
import { PersonalBotRows } from '../session/overview/PersonalBotRows';
import { BotPairing } from './BotPairing';
import { PersonalTelegramPart } from './PersonalTelegramPart';
import { personalPollInterval } from './usePersonalTelegram';

const nova: PersonalTelegramBot = { bot_id: 'b1', name: 'Nova', icon: 'avatar:211', color: 'purple', paired: null, invite: null };
const invite = { url: 'https://t.me/pals_bot?start=abc', expires_at: 2_000_000_000, qr: ['10', '01'] };

const status = (bot: Partial<PersonalTelegramBot> = {}, extra: Partial<PersonalTelegramStatus> = {}): PersonalTelegramStatus => ({
  state: 'connected',
  enabled: true,
  can_manage: true,
  bot: { name: 'Pals', username: 'pals_bot' },
  accounts: [],
  link: null,
  error: null,
  bots: [{ ...nova, ...bot }],
  ...extra,
});

const pairing = (value: PersonalTelegramStatus) =>
  renderToStaticMarkup(<BotPairing bot={value.bots[0]!} status={value} telegram={{ busy: false, act: vi.fn() }} />);

describe('BotPairing', () => {
  it('offers an invitation, then shows the link and a way to cancel it', () => {
    expect(pairing(status())).toContain('Invite');
    const html = pairing(status({ invite }));
    expect(html).toContain('start=abc');
    expect(html).toContain('Copy');
    expect(html).toContain('Cancel link');
    expect(html).toContain('New link');
  });

  it('names the paired person with an Unpair button and no invitation', () => {
    const html = pairing(status({ paired: { name: 'Ada', username: 'ada', linked_at: 0 } }));
    expect(html).toContain('Ada');
    expect(html).toContain('Unpair');
    expect(html).not.toContain('Invite');
  });

  it('cannot invite while switched off', () => {
    expect(pairing(status({}, { enabled: false }))).toContain('disabled');
  });

  it('re-reads quickly while a link is open', () => {
    expect(personalPollInterval(status({ invite }))).toBe(2_000);
    expect(personalPollInterval(status())).toBe(10_000);
  });
});

describe('connected views', () => {
  let host: HTMLDivElement;
  let root: Root;
  let calls: string[];
  let current: PersonalTelegramStatus;

  const api = {
    workspaceClient: () => ({
      request: async (method: string, path: string) => {
        calls.push(`${method} ${path}`);
        if (method === 'POST' && path.endsWith('/invite')) current = status({ invite });
        return current;
      },
    }),
  } as unknown as ApiClient;

  beforeEach(() => {
    (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
    calls = [];
    current = status();
    host = document.body.appendChild(document.createElement('div'));
    root = createRoot(host);
  });
  afterEach(() => {
    act(() => root.unmount());
    host.remove();
  });

  const button = (label: string) =>
    [...host.querySelectorAll('button')].find((node) => node.textContent?.trim() === label)!;

  it('the settings part lists the bots and invites', async () => {
    await act(async () => root.render(<PersonalTelegramPart api={api} />));
    expect(host.textContent).toContain('Personal bots');
    expect(host.textContent).toContain('Nova');
    expect(host.textContent).not.toContain('Link your account');
    await act(async () => button('Invite').click());
    expect(calls).toContain('POST /api/v1/telegram/personal/bots/b1/invite');
    expect(host.textContent).toContain('start=abc');
  });

  it('the overview row invites and opens the Telegram page', async () => {
    const open = vi.fn();
    await act(async () =>
      root.render(<PersonalBotRows bot={{ folder: '/f', permissions: undefined }} api={api} botId="b1" onOpenTelegram={open} />),
    );
    await act(async () => button('Invite').click());
    expect(open).toHaveBeenCalled();
  });
});
