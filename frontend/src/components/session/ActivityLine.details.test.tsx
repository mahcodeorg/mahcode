// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { BackgroundProcess } from '../../api/types';
import { deriveActivity, type ActivitySource } from '../../session/activity';
import { initialSessionState, type ToolCard, type TranscriptItem } from '../../session/state';
import { ActivityLine } from './ActivityLine';
import { ProcessLinkContext } from './processes/parts';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const NOW = 2_000_000;
const LONG = `gh run rerun 52305217807 --failed && sleep 3 &&\n  gh run watch 52305217807 ${'--x '.repeat(40)}`;

const card = (callId: string, over: Partial<ToolCard> = {}): ToolCard => ({
  callId, name: 'run_command', args: { CommandLine: LONG }, output: null, isError: false, completed: false, startedAt: NOW - 60_000, ...over,
});
const items = (...tools: ToolCard[]): TranscriptItem[] => [
  { kind: 'assistant', key: 'a', messageId: 'm', content: '', thinking: null, thinkingDone: true, tools, streaming: true, startedAt: NOW, durationMs: null },
];
const source = (over: Partial<ActivitySource> = {}): ActivitySource => ({ ...initialSessionState('s'), lastEventAt: NOW, turnStartedAt: NOW, ...over });

async function mount(initial: ActivitySource, running = true, open = vi.fn()) {
  const host = document.body.appendChild(document.createElement('div'));
  const root = createRoot(host);
  const render = (next: ActivitySource, isRunning = running) =>
    act(async () =>
      root.render(
        <ProcessLinkContext.Provider value={{ byCallId: () => undefined, open }}>
          <ActivityLine source={next} running={isRunning} />
        </ProcessLinkContext.Provider>,
      ),
    );
  await render(initial);
  const button = () => host.querySelector<HTMLButtonElement>('button[aria-expanded]');
  const details = () => host.querySelector('[data-testid="activity-details"]');
  const click = () => act(async () => button()!.click());
  return { host, render, button, details, click, unmount: () => act(async () => root.unmount()) };
}

describe('activity line details', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(NOW);
  });
  afterEach(() => {
    vi.useRealTimers();
    document.body.innerHTML = '';
  });

  it.each(['Bash', 'shell', 'exec_command', 'run_command'])('calls %s a command', (name) => {
    const args = name === 'run_command' ? { CommandLine: 'ls' } : { command: 'ls' };
    const activity = deriveActivity(source({ items: items(card('c', { name, args })) }), true, NOW);
    expect(activity).toMatchObject({ label: 'Running command', detail: 'ls' });
  });

  it('shows one ellipsis and leaves the cutting to CSS', async () => {
    const t = await mount(source({ items: items(card('c')) }));
    expect(t.button()!.textContent).toContain('--x --x…');
    expect(t.button()!.textContent).not.toContain('……');
    await t.unmount();
  });

  it('opens the full command with a copy button, and brings it into view', async () => {
    const scrolled = vi.fn();
    HTMLElement.prototype.scrollIntoView = scrolled;
    const t = await mount(source({ items: items(card('c')) }));
    expect(t.button()!.getAttribute('aria-expanded')).toBe('false');
    await t.click();
    expect(t.button()!.getAttribute('aria-expanded')).toBe('true');
    expect(t.details()!.querySelector('pre')!.textContent).toBe(`$ ${LONG}`);
    expect(t.details()!.querySelector('[aria-label="Copy command"]')).not.toBeNull();
    const pre = t.details()!.querySelector('pre');
    await act(async () => vi.advanceTimersByTime(3000));
    expect(t.details()!.querySelector('pre')).toBe(pre);
    expect(scrolled).toHaveBeenCalledTimes(1);
    await t.unmount();
  });

  it('closes when the call ends, even if another one starts', async () => {
    const t = await mount(source({ items: items(card('c')) }));
    await t.click();
    await t.render(source({ items: items(card('c', { completed: true, output: 'ok' }), card('d')) }));
    expect(t.details()).toBeNull();
    expect(t.button()!.getAttribute('aria-expanded')).toBe('false');
    await t.unmount();
  });

  it('lists every running tool with its own time, and arguments for other tools', async () => {
    const read = card('r', { name: 'read', args: { path: '/a.rs' }, startedAt: NOW - 5_000 });
    const t = await mount(source({ items: items(card('c'), read) }));
    await t.click();
    const text = t.details()!.textContent!;
    expect(text).toContain('1m 00s');
    expect(text).toContain('5s');
    expect(text).toContain('"path": "/a.rs"');
    await t.render(source({ items: items(card('c', { completed: true }), read) }));
    expect(t.details()!.querySelectorAll('pre')).toHaveLength(1);
    await t.unmount();
  });

  it('shows each background command in full, with its log', async () => {
    const process = (id: string, command: string): BackgroundProcess => ({
      id, session_id: 's', engine: 'native', command, cwd: null, status: 'running', exit_code: null, pid: 1,
      started_at: new Date(NOW - 1000).toISOString(), ended_at: null, log_path: '/l', killable: true, detached: false, tool_call_id: null,
    });
    const open = vi.fn();
    const t = await mount(source({ processes: [process('p1', 'npm run dev\n--host'), process('p2', 'cargo watch')] }), false, open);
    await t.click();
    expect([...t.details()!.querySelectorAll('pre')].map((p) => p.textContent)).toEqual(['$ npm run dev\n--host', '$ cargo watch']);
    await act(async () => [...t.details()!.querySelectorAll('button')].find((b) => b.textContent === 'Open log')!.click());
    expect(open).toHaveBeenCalledWith('p1');
    await t.unmount();
  });

  it('is plain text while thinking, and announces a quiet line without its seconds', async () => {
    const t = await mount(source({ phase: { kind: 'thinking', since: NOW } }));
    expect(t.button()).toBeNull();
    await t.render(source({ lastEventAt: NOW - 45_000 }));
    expect(t.host.querySelector('[role="status"]')!.textContent).toBe('Working');
    expect(t.button()).toBeNull();
    await t.unmount();
  });
});
