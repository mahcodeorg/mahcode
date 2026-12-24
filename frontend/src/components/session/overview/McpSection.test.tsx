// @vitest-environment happy-dom
import { act, type ComponentProps } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { McpServerStatus } from '../../../api/types';
import { MCP_OPEN_KEY } from '../../../session/overviewModel';
import { McpSection } from './McpSection';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const server = (name: string, status: string): McpServerStatus => ({ name, source: 'project', status });
const healthy = [server('alpha', 'connected; discovered 3 tools'), server('beta', 'connected; discovered 1 tools')];

let cleanup: (() => void)[] = [];
beforeEach(() => {
  const values = new Map<string, string>();
  vi.stubGlobal('localStorage', {
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => void values.set(key, value),
  });
});
afterEach(() => {
  for (const done of cleanup) done();
  cleanup = [];
  vi.unstubAllGlobals();
});

function open(props: Partial<ComponentProps<typeof McpSection>> = {}) {
  const container = document.createElement('div');
  document.body.appendChild(container);
  const root = createRoot(container);
  cleanup.push(() => {
    act(() => root.unmount());
    container.remove();
  });
  act(() =>
    root.render(
      <McpSection data={healthy} loading={false} error={null} onRetry={vi.fn()} onCheck={vi.fn()} {...props} />,
    ),
  );
  const header = () => container.querySelector('button[aria-expanded]') as HTMLButtonElement;
  const list = () => container.querySelector('ul');
  return { container, header, list };
}

describe('MCP servers in the overview', () => {
  it('is folded to the count, opens and closes, and remembers the choice', () => {
    const first = open();
    expect(first.header().textContent).toContain('2/2 connected');
    expect(first.header().getAttribute('aria-expanded')).toBe('false');
    expect(first.list()).toBeNull();

    act(() => first.header().click());
    expect(first.header().getAttribute('aria-expanded')).toBe('true');
    expect(first.list()?.textContent).toContain('alpha');
    expect(localStorage.getItem(MCP_OPEN_KEY)).toBe('1');
    expect(open().list()).not.toBeNull();

    act(() => first.header().click());
    expect(first.list()).toBeNull();
    expect(open().list()).toBeNull();
  });

  it('names failed, blocked and connecting servers while folded, without opening', () => {
    const view = open({
      data: [
        ...healthy,
        server('gamma', 'failed: spawn error'),
        server('delta', 'blocked: project not trusted'),
        server('eps', 'connecting…'),
      ],
    });
    expect(view.header().textContent).toContain('2/5 connected · 1 failed · 1 blocked · 1 connecting');
    expect(view.header().querySelector('.text-danger')?.textContent).toContain('1 failed');
    expect(view.header().title).toContain('1 failed');
    expect(view.list()).toBeNull();
  });

  it('offers Check now beside the header without toggling it', () => {
    const onCheck = vi.fn();
    const view = open({ data: [server('alpha', 'not started')], onCheck });
    const check = [...view.container.querySelectorAll('button')].find((b) => b.textContent === 'Check now')!;
    act(() => check.click());
    expect(onCheck).toHaveBeenCalled();
    expect(view.list()).toBeNull();
    expect(view.header().contains(check)).toBe(false);
  });

  it('shows a failed load and its retry while folded', () => {
    const onRetry = vi.fn();
    const view = open({ data: null, error: 'daemon unreachable', onRetry });
    expect(view.header().textContent).toContain('Couldn’t load');
    const retry = [...view.container.querySelectorAll('button')].find((b) => b.textContent === 'Retry')!;
    act(() => retry.click());
    expect(onRetry).toHaveBeenCalled();
  });
});
