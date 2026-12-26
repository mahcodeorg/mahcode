// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { BotContextChange, BotContextItem } from '../../../../api/botContext';
import { ApiError } from '../../../../api/errors';
import type { ApiClient } from '../../../../api/http';
import { ContextHistory } from './ContextHistory';
import { ContextItems } from './ContextItems';

const item = (over: Partial<BotContextItem>): BotContextItem => ({
  id: 'i1',
  section: 'focus',
  text: 'Ship it',
  status: 'active',
  pinned: false,
  edited_by: 'bot',
  source_message_id: null,
  source_quote: null,
  created_at: 1,
  updated_at: 1,
  confirmed_at: null,
  ...over,
});

const change = (n: number, over: Partial<BotContextChange> = {}): BotContextChange => ({
  id: `c${n}`,
  item_id: `i${n}`,
  action: 'add',
  actor: 'bot',
  trigger: 'idle',
  before: null,
  after: item({ id: `i${n}`, text: `fact ${n}.` }),
  quote: null,
  created_at: n,
  undone: false,
  ...over,
});

/** The daemon's log, newest first, per bot. */
let logs: Record<string, BotContextChange[]>;
let paths: string[];
let failOlder: boolean;
let unpaged: boolean;
/** Set to hold responses back until called. */
let gate: (() => void)[] | null;

const request = async (method: string, path: string) => {
  paths.push(`${method} ${path}`);
  const url = new URL(path, 'http://d');
  const botId = url.pathname.split('/')[3]!;
  if (method === 'POST') {
    const id = url.pathname.split('/')[6];
    logs[botId] = [
      change(1000 + paths.length, { action: 'undo' }),
      ...logs[botId]!.map((c) => (c.id === id ? { ...c, undone: true } : c)),
    ];
    return undefined;
  }
  const before = url.searchParams.get('before');
  if (before && failOlder) throw new ApiError('500 broken', 500);
  const from = before ? logs[botId]!.findIndex((c) => c.id === before) + 1 : 0;
  const changes = logs[botId]!.slice(from, from + Number(url.searchParams.get('limit')));
  const more = from + changes.length < logs[botId]!.length;
  const page = unpaged ? { changes } : { changes, next_cursor: more ? changes[changes.length - 1]!.id : null };
  if (gate) await new Promise<void>((resolve) => gate!.push(resolve));
  return page;
};
const api = { workspaceClient: () => ({ request }) } as unknown as ApiClient;
const newest = (count: number) => Array.from({ length: count }, (_, i) => change(count - i));

let root: Root;
const text = () => document.body.textContent ?? '';
const rows = () => [...document.querySelectorAll('[data-change-id]')];
const ids = () => rows().map((r) => r.getAttribute('data-change-id'));
const button = (label: string) =>
  [...document.querySelectorAll('button')].find((b) => b.textContent?.trim().startsWith(label));
const tap = (el: Element | undefined) => act(async () => (el as HTMLElement).click());
const release = () =>
  act(async () => {
    const held = gate ?? [];
    gate = null;
    held.forEach((resolve) => resolve());
  });
const show = (revision = 1, botId = 'b1') =>
  act(async () => root.render(<ContextHistory api={api} botId={botId} revision={revision} onUndone={() => {}} />));

beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  logs = { b1: newest(45) };
  paths = [];
  failOlder = false;
  unpaged = false;
  gate = null;
  root = createRoot(document.body.appendChild(document.createElement('div')));
});

afterEach(async () => {
  await act(async () => root.unmount());
  document.body.innerHTML = '';
  vi.unstubAllGlobals();
});

describe('Bot Context history paging', () => {
  it('pages back to the first change and says when there is no more', async () => {
    await show();
    expect(rows()).toHaveLength(20);
    await tap(button('Show older'));
    expect(rows()).toHaveLength(40);
    await tap(button('Show older'));
    expect(rows()).toHaveLength(45);
    expect(new Set(ids()).size).toBe(45);
    expect(button('Show older')).toBeUndefined();
    expect(text()).toContain('No older changes.');
  });

  it('shows loading, then an error that can be retried', async () => {
    await show();
    gate = [];
    await tap(button('Show older'));
    expect(button('Loading older changes…')!.disabled).toBe(true);
    await release();
    failOlder = true;
    await tap(button('Show older'));
    expect(text()).toContain('500 broken');
    failOlder = false;
    await tap(button('Retry'));
    expect(rows()).toHaveLength(45);
  });

  it('keeps older pages across a refresh, with newer changes and flags', async () => {
    await show();
    await tap(button('Show older'));
    logs.b1 = [change(47), change(46), ...logs.b1!];
    logs.b1[35] = { ...logs.b1[35]!, undone: true };
    await show(2);
    expect(ids()).toEqual(logs.b1!.slice(0, 42).map((c) => c.id));
    expect(rows()[35]!.textContent).toContain('Undone');
    await tap(button('Show older'));
    expect(ids()).toEqual(logs.b1!.map((c) => c.id));
  });

  it('finds the oldest shown change even behind more than one page of new ones', async () => {
    await show();
    logs.b1 = [...Array.from({ length: 600 }, (_, i) => change(700 - i)), ...logs.b1!];
    await show(2);
    expect(ids()).toEqual(logs.b1!.slice(0, 620).map((c) => c.id));
  });

  it('marks an undone change on an older page without losing pages', async () => {
    await show();
    await tap(button('Show older'));
    await tap(rows()[30]!.querySelectorAll('button')[1]);
    expect(rows()).toHaveLength(41);
    expect(rows()[31]!.textContent).toContain('Undone');
  });

  it('re-reads when a refresh overlapped an older page', async () => {
    await show();
    gate = [];
    await tap(button('Show older'));
    logs.b1 = [change(46), ...logs.b1!];
    await show(2);
    await release();
    expect(ids()).toEqual(logs.b1!.slice(0, 41).map((c) => c.id));
  });

  it('drops late responses for another bot', async () => {
    logs.b2 = [change(900)];
    await show();
    gate = [];
    await tap(button('Show older'));
    const late = gate;
    gate = null;
    await show(1, 'b2');
    await act(async () => late.forEach((resolve) => resolve()));
    expect(ids()).toEqual(['c900']);
  });

  it('claims no end and offers no paging on an older daemon', async () => {
    unpaged = true;
    await show();
    expect(rows()).toHaveLength(45);
    expect(button('Show older')).toBeUndefined();
    expect(text()).not.toContain('No older changes.');
  });
});

describe('Bot Context history entries', () => {
  it('shows an unchanged text once, with what moved, and expands to the quote', async () => {
    const before = item({ text: 'Back button on phones' });
    logs.b1 = [change(1, { action: 'done', before, after: { ...before, status: 'done' }, quote: 'merged and pushed' })];
    await show();
    expect(text().split('Back button on phones')).toHaveLength(2);
    expect(text()).toContain('active → done');
    expect(text()).not.toContain('merged and pushed');
    expect(button('Undo')).toBeDefined();
    const toggle = rows()[0]!.querySelector('button')!;
    expect(toggle.getAttribute('aria-expanded')).toBe('false');
    await tap(toggle);
    expect(toggle.getAttribute('aria-expanded')).toBe('true');
    expect(document.getElementById(toggle.getAttribute('aria-controls')!)!.textContent).toContain('merged and pushed');
    expect(text().split('Back button on phones')).toHaveLength(2);
  });

  it('shows the new wording short, and before and after when expanded', async () => {
    logs.b1 = [change(1, { action: 'update', before: item({ text: 'Ship 1.5' }), after: item({ text: 'Ship 1.6' }) })];
    await show();
    expect(text()).toContain('Ship 1.6');
    expect(text()).not.toContain('Ship 1.5');
    await tap(rows()[0]!.querySelector('button')!);
    expect(text()).toContain('Before: Ship 1.5');
    expect(text()).toContain('After: Ship 1.6');
  });
});

describe('Done and Outdated items', () => {
  it('shows the most recently updated 20, then more, with true totals', async () => {
    const done = Array.from({ length: 45 }, (_, i) =>
      item({ id: `d${i}`, text: `done ${i}.`, status: 'done', updated_at: (i * 7) % 45 }),
    );
    const onPatch = vi.fn();
    await act(async () =>
      root.render(<ContextItems items={done} actions={{ busy: false, onEdit: vi.fn(), onPatch, onDelete: vi.fn() }} />),
    );
    await tap(button('Done (45)'));
    const shown = () => [...document.querySelectorAll('[data-item-id]')].map((r) => r.getAttribute('data-item-id'));
    const sorted = [...done].sort((a, b) => b.updated_at - a.updated_at).map((i) => i.id);
    expect(shown()).toEqual(sorted.slice(0, 20));
    await tap(button('Show more (25 left)'));
    await tap(button('Show more (5 left)'));
    expect(shown()).toEqual(sorted);
    expect(button('Show more')).toBeUndefined();
    await tap(document.querySelectorAll('[data-item-id]')[44]!.querySelector('button')!);
    await tap(button('Make active'));
    expect(onPatch).toHaveBeenCalledWith(expect.objectContaining({ id: sorted[44] }), { status: 'active' });
  });
});
