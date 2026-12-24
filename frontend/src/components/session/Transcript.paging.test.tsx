// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { AssistantItem, TranscriptItem } from '../../session/state';
import { Transcript } from './Transcript';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

function assistantWithTool(key: string, content = ''): AssistantItem {
  return {
    kind: 'assistant',
    key,
    messageId: key,
    startedAt: 1000,
    thinking: null,
    thinkingDone: true,
    content,
    tools: [
      {
        callId: `c-${key}`,
        name: 'read',
        args: { path: `${key}.ts` },
        output: 'ok',
        isError: false,
        completed: true,
      },
    ],
    durationMs: 500,
    streaming: false,
  };
}

function mockScrollMetrics(el: HTMLDivElement, metrics: { scrollHeight: number; clientHeight: number; scrollTop: number }) {
  Object.defineProperty(el, 'scrollHeight', { configurable: true, get: () => metrics.scrollHeight });
  Object.defineProperty(el, 'clientHeight', { configurable: true, get: () => metrics.clientHeight });
  Object.defineProperty(el, 'scrollTop', {
    configurable: true,
    get: () => metrics.scrollTop,
    set: (v: number) => {
      metrics.scrollTop = Math.max(0, Math.min(v, Math.max(0, metrics.scrollHeight - metrics.clientHeight)));
    },
  });
}

describe('Transcript paging & headless turn expansion', () => {
  let host: HTMLDivElement;
  let root: Root;

  beforeEach(() => {
    host = document.createElement('div');
    document.body.appendChild(host);
    root = createRoot(host);
  });

  afterEach(() => {
    act(() => root.unmount());
    host.remove();
  });

  it('renders a clickable "Load earlier messages" button that triggers onLoadMore and preserves anchor instead of snapping to bottom', () => {
    const onLoadMore = vi.fn();
    const initialItems: TranscriptItem[] = [
      assistantWithTool('a2', 'Final answer'),
    ];

    act(() => {
      root.render(
        <Transcript
          items={initialItems}
          running={false}
          retry={null}
          loaded
          hasMoreHistory
          onLoadMore={onLoadMore}
          sessionId="s1"
        />,
      );
    });

    const scroller = host.querySelector('.overflow-y-auto') as HTMLDivElement;
    expect(scroller).toBeTruthy();
    const metrics = { scrollHeight: 1500, clientHeight: 500, scrollTop: 0 };
    mockScrollMetrics(scroller, metrics);
    onLoadMore.mockClear();

    const loadBtn = Array.from(host.querySelectorAll('button')).find((b) =>
      b.textContent?.includes('Load earlier messages'),
    );
    expect(loadBtn).toBeTruthy();
    expect(loadBtn?.getAttribute('type')).toBe('button');

    act(() => {
      loadBtn!.click();
    });
    expect(onLoadMore).toHaveBeenCalledTimes(1);

    // Simulate prepend_history landing with taller content: because the click unstuck
    // from bottom, scrollTop must preserve the anchor (prevScrollTop 0 + delta 1000 = 1000)
    // instead of snapping to bottom (2500 - 500 = 2000).
    const prepended: TranscriptItem[] = [
      { kind: 'user', key: 'u0', text: 'Earlier prompt' },
      assistantWithTool('a1'),
      assistantWithTool('a2', 'Final answer'),
    ];
    metrics.scrollHeight = 2500;
    act(() => {
      root.render(
        <Transcript
          items={prepended}
          running={false}
          retry={null}
          loaded
          hasMoreHistory={false}
          onLoadMore={onLoadMore}
          sessionId="s1"
        />,
      );
    });

    expect(scroller.scrollTop).toBe(1000);
  });

  it('keeps a headless leading turn expanded when older steps and its user message are prepended', () => {
    const initialItems: TranscriptItem[] = [
      assistantWithTool('a2'),
      assistantWithTool('a3', 'All done.'),
    ];

    act(() => {
      root.render(
        <Transcript
          items={initialItems}
          running={false}
          retry={null}
          loaded
          hasMoreHistory
          sessionId="s2"
        />,
      );
    });

    const getHeader = () => host.querySelector('[data-testid="turn-header"]') as HTMLButtonElement;
    expect(getHeader().getAttribute('aria-expanded')).toBe('false');

    // Expand the collapsed headless turn.
    act(() => {
      getHeader().click();
    });
    expect(getHeader().getAttribute('aria-expanded')).toBe('true');

    // Prepend an older step of the same headless turn (turn.id shifts from 'a2' -> 'a1').
    act(() => {
      root.render(
        <Transcript
          items={[assistantWithTool('a1'), assistantWithTool('a2'), assistantWithTool('a3', 'All done.')]}
          running={false}
          retry={null}
          loaded
          hasMoreHistory
          sessionId="s2"
        />,
      );
    });
    expect(getHeader().getAttribute('aria-expanded')).toBe('true');

    // Prepend the turn's user message (turn.id shifts from 'a1' -> 'u1').
    act(() => {
      root.render(
        <Transcript
          items={[
            { kind: 'user', key: 'u1', text: 'Run all checks' },
            assistantWithTool('a1'),
            assistantWithTool('a2'),
            assistantWithTool('a3', 'All done.'),
          ]}
          running={false}
          retry={null}
          loaded
          hasMoreHistory={false}
          sessionId="s2"
        />,
      );
    });
    expect(getHeader().getAttribute('aria-expanded')).toBe('true');
  });

  it('does not call onTrimToLatest when already near the bottom, and trims only after returning from scrolled away', () => {
    const onTrimToLatest = vi.fn();
    const items: TranscriptItem[] = Array.from({ length: 70 }, (_, i) => ({
      kind: 'user' as const,
      key: `u-${i}`,
      text: `msg ${i}`,
    }));

    act(() => {
      root.render(
        <Transcript
          items={items}
          running={false}
          retry={null}
          loaded
          hasMoreHistory={false}
          onTrimToLatest={onTrimToLatest}
          sessionId="s3"
        />,
      );
    });

    const scroller = host.querySelector('.overflow-y-auto') as HTMLDivElement;
    const metrics = { scrollHeight: 5000, clientHeight: 500, scrollTop: 4500 };
    mockScrollMetrics(scroller, metrics);

    // Already near bottom (stickRef = true): scroll event must NOT trim.
    act(() => {
      scroller.dispatchEvent(new Event('scroll'));
    });
    expect(onTrimToLatest).not.toHaveBeenCalled();

    // User scrolls away from bottom.
    metrics.scrollTop = 1000;
    act(() => {
      scroller.dispatchEvent(new Event('scroll'));
    });
    expect(onTrimToLatest).not.toHaveBeenCalled();

    // User scrolls back to bottom -> genuine return to bottom triggers trim.
    metrics.scrollTop = 4500;
    act(() => {
      scroller.dispatchEvent(new Event('scroll'));
    });
    expect(onTrimToLatest).toHaveBeenCalledTimes(1);
  });
});
