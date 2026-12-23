// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { SessionRecord } from '../../api/types';
import { useNow } from '../../lib/useNow';
import { SessionMiniRow } from './SessionMiniRow';

const START = Date.parse('2026-12-23T12:00:00Z');

const session: SessionRecord = {
  id: 's1', project_id: 'p1', workspace_id: 'w1', parent_session_id: null, agent: 'coder', title: 'Task',
  status: 'idle', selected_model: null, created_at: new Date(START).toISOString(),
  updated_at: new Date(START).toISOString(),
};

function Rows() {
  const nowMs = useNow();
  return <SessionMiniRow session={session} selected={false} showModel={false} nowMs={nowMs} />;
}

function hide(hidden: boolean) {
  Object.defineProperty(document, 'hidden', { configurable: true, get: () => hidden });
  act(() => {
    document.dispatchEvent(new Event('visibilitychange'));
  });
}

afterEach(() => {
  vi.useRealTimers();
  Reflect.deleteProperty(document, 'hidden');
});

describe('sidebar clock', () => {
  it('ages an unchanged row, pauses while hidden and catches up when shown', () => {
    vi.useFakeTimers({ now: START });
    const host = document.createElement('div');
    const root = createRoot(host);
    act(() => root.render(<Rows />));
    expect(host.textContent).toContain('just now');

    act(() => vi.advanceTimersByTime(5 * 60_000));
    expect(host.textContent).toContain('5m ago');
    expect(vi.getTimerCount()).toBe(1);

    hide(true);
    expect(vi.getTimerCount()).toBe(0);
    act(() => vi.advanceTimersByTime(60 * 60_000));
    expect(host.textContent).toContain('5m ago');
    hide(false);
    expect(host.textContent).toContain('1h ago');

    act(() => root.unmount());
    expect(vi.getTimerCount()).toBe(0);
  });
});
