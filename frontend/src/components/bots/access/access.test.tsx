// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { AccessRequest, BotAccess } from '../../../api/access';
import type { ApiClient } from '../../../api/http';
import { AccessCard } from './AccessCard';
import { openRequests } from './AccessCards';
import { folderName } from './FolderPath';
import { FolderAccess } from './FolderAccess';

Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });

let root: Root | null = null;

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  document.body.innerHTML = '';
});

async function render(children: React.ReactNode) {
  const host = document.body.appendChild(document.createElement('div'));
  root = createRoot(host);
  await act(async () => root!.render(children));
}

const all = (selector: string) => [...document.querySelectorAll<HTMLElement>(selector)];
const button = (label: string) =>
  all('button').find((b) => (b.getAttribute('aria-label') ?? b.textContent?.trim()) === label);
const choice = (label: string) =>
  all('input[type=radio]').find((i) => i.closest('label')?.textContent?.includes(label))!;
const press = (element: HTMLElement) => act(async () => element.click());
const text = () => document.body.textContent ?? '';

const bot = { name: 'Nova', icon: 'avatar:211' };
const request: AccessRequest = {
  id: 'r1',
  bot_id: 'b1',
  path: '/home/ana/Documents/taxes',
  write: true,
  reason: 'To add up the receipts.',
  status: 'pending',
  created_at: 1,
  decided_at: null,
  notice_id: null,
};

describe('AccessCard', () => {
  it('shows who asks, the whole path, the bot’s words and three answers', async () => {
    const onAnswer = vi.fn();
    await render(<AccessCard bot={bot} request={request} onAnswer={onAnswer} />);
    expect(text()).toContain('Nova');
    expect(text()).toContain('/home/ana/Documents/');
    expect(text()).toContain('taxes');
    expect(text()).toContain('Nova says');
    expect(text()).toContain('To add up the receipts.');
    for (const [label, answer] of [
      ['Allow', 'allow'],
      ['Read only', 'read_only'],
      ['Deny', 'deny'],
    ] as const) {
      await press(button(label)!);
      expect(onAnswer).toHaveBeenLastCalledWith(answer);
    }
  });

  it('offers no “Read only” for a read request and says when the reason is hidden', async () => {
    await render(<AccessCard bot={bot} request={{ ...request, write: false, reason: '' }} onAnswer={() => {}} />);
    expect(button('Read only')).toBeUndefined();
    expect(text()).toContain('Its reason is hidden while the chat is private.');
  });

  it('is calm once answered', async () => {
    await render(<AccessCard bot={bot} request={{ ...request, status: 'read_only' }} onAnswer={() => {}} />);
    expect(text()).toContain('Allowed: read only');
    expect(all('button')).toHaveLength(0);
  });
});

it('keeps only waiting requests and fresh answers the chat does not show yet', () => {
  const now = Math.floor(Date.now() / 1000);
  const fresh = { ...request, id: 'r2', status: 'allowed' as const, decided_at: now, notice_id: 'm1' };
  const old = { ...fresh, id: 'r3', decided_at: now - 3600, notice_id: 'm2' };
  const state = { access: { requests: [request, fresh, old] } as unknown as BotAccess, error: null, busy: false, act: vi.fn() };
  expect(openRequests(state).map((r) => r.id)).toEqual(['r2', 'r1']);
  expect(openRequests(state, new Set(['m1'])).map((r) => r.id)).toEqual(['r1']);
});

it('splits a path into the folder’s name and where it is', () => {
  expect(folderName('/a/b/c')).toEqual({ name: 'c', parent: '/a/b' });
  expect(folderName('/a')).toEqual({ name: 'a', parent: '/' });
});

it('lists the folders, adds and removes them, and picks who sends requests', async () => {
  let access: BotAccess = {
    folder: '/home/ana/mahcode-bots/nova',
    folders: [{ id: 'f1', path: '/home/ana/photos', write: false, created_at: 1, available: true }],
    requests: [],
    send_to: null,
    send_options: [{ bot_id: 'b2', name: 'Rex', icon: 'avatar:212', color: 'blue', kind: 'personal' }],
    telegram: true,
  };
  const calls: [string, string, unknown][] = [];
  const api = {
    workspaceClient: () => ({
      request: async (method: string, path: string, body?: unknown) => {
        calls.push([method, path, body]);
        if (method === 'DELETE') access = { ...access, folders: [] };
        if (method === 'PUT') access = { ...access, send_to: (body as { bot_id: string }).bot_id };
        return access;
      },
    }),
  } as unknown as ApiClient;
  await render(<FolderAccess api={api} botId="b1" botName="Nova" botIcon="avatar:211" />);

  const rows = () => all('ul[aria-label="Folders it can use"] > li, [aria-label="Folders it can use"] li');
  expect(rows()).toHaveLength(2);
  expect(rows()[0]!.textContent).toContain('Its own folder');
  expect(rows()[1]!.textContent).toContain('Read only');

  await press(button('Add folder')!);
  const input = document.querySelector<HTMLInputElement>('input[type=text], input:not([type])')!;
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, ' /srv/music ');
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
  await press(choice('Read and change'));
  await press(button('Add')!);
  expect(calls).toContainEqual(['POST', '/api/bots/b1/access/folders', { path: '/srv/music', write: true }]);

  await press(button('Remove /home/ana/photos')!);
  expect(rows()).toHaveLength(1);

  await press(choice('Rex'));
  expect(calls).toContainEqual(['PUT', '/api/bots/b1/access/send-to', { bot_id: 'b2' }]);
  expect(text()).toContain('Whoever is paired with the bot you choose can allow or deny.');
});
