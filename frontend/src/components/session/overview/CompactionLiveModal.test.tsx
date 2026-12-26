// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import type { ApiClient } from '../../../api/http';
import type { CompactionLiveSnapshot } from '../../../api/types';
import { EMPTY_PROGRESS } from '../../../session/summaryProgress';
import { CompactionCard } from './CompactionCard';
import { CompactionLiveModal } from './CompactionLiveModal';
import { applyCompactionEvent, mergeLiveSnapshot } from './compactionLiveState';

const baseLive = (): CompactionLiveSnapshot => ({
  seq: 1,
  active: true,
  status: 'running',
  model: 'anthropic/claude',
  started_at_ms: 1_000,
  elapsed_ms: 2_500,
  stage: 'reading',
  queued: false,
  retry: null,
  attempt: 1,
  quality_retry_reason: null,
  input: {
    total_messages: 10,
    older_message_count: 2,
    kept_tail_count: 4,
    kept_turns: 2,
    tokens_before: 12_000,
    context_tokens_before: 15_000,
    has_previous_checkpoint: true,
    previous_checkpoint_chars: 18,
    previous_checkpoint_preview: 'Previous summary.',
    input_chars: 420,
    older_messages: [
      { role: 'user', chars: 12, preview: 'old question', created_at: 100 },
      { role: 'assistant', chars: 10, preview: 'old answer', created_at: 200 },
    ],
    omitted_messages: 0,
  },
  thinking_text: '',
  thinking_chars: 0,
  thinking_truncated: false,
  output_text: '',
  output_chars: 0,
  output_truncated: false,
  words: 0,
  tokens_after: null,
  compacted_message_count: null,
  error: null,
});

describe('CompactionCard clickable', () => {
  it('renders a button when onOpen is provided', () => {
    const html = renderToStaticMarkup(
      <CompactionCard
        compaction={{ since: Date.now() - 5_000, progress: { ...EMPTY_PROGRESS, thinking: true } }}
        onOpen={() => undefined}
      />,
    );
    expect(html).toContain('aria-label="Inspect live compaction"');
    expect(html).toContain('<button');
  });

  it('does not render a button when onOpen is omitted', () => {
    const html = renderToStaticMarkup(
      <CompactionCard compaction={{ since: null, progress: EMPTY_PROGRESS }} />,
    );
    expect(html).not.toContain('<button');
  });
});

describe('mergeLiveSnapshot', () => {
  it('never overwrites a terminal state with an older active snapshot', () => {
    const terminal: CompactionLiveSnapshot = {
      ...baseLive(),
      seq: 5,
      active: false,
      status: 'completed',
      output_text: 'Final summary',
      output_chars: 13,
      tokens_after: 3_000,
    };
    const staleActive: CompactionLiveSnapshot = {
      ...baseLive(),
      seq: 3,
      active: true,
      status: 'running',
      output_text: 'partial',
      output_chars: 7,
    };
    expect(mergeLiveSnapshot(terminal, staleActive)).toEqual(terminal);
  });

  it('preserves newer WS deltas on the same attempt while adopting server metadata', () => {
    const prev: CompactionLiveSnapshot = {
      ...baseLive(),
      model: null,
      input: null,
      stage: 'writing',
      thinking_text: 'deep thought',
      thinking_chars: 12,
      output_text: 'Hello world from WS',
      output_chars: 19,
      words: 4,
    };
    const incoming: CompactionLiveSnapshot = {
      ...baseLive(),
      seq: 2,
      model: 'openai/gpt-5',
      output_text: 'Hello',
      output_chars: 5,
      words: 1,
    };
    const merged = mergeLiveSnapshot(prev, incoming);
    expect(merged?.model).toBe('openai/gpt-5');
    expect(merged?.input?.older_message_count).toBe(2);
    expect(merged?.output_text).toBe('Hello world from WS');
    expect(merged?.output_chars).toBe(19);
    expect(merged?.thinking_text).toBe('deep thought');
    expect(merged?.stage).toBe('writing');
  });

  it('resets to server state on a higher quality-retry attempt', () => {
    const pass1: CompactionLiveSnapshot = {
      ...baseLive(),
      attempt: 1,
      output_text: 'too short',
      output_chars: 9,
      stage: 'writing',
    };
    const pass2: CompactionLiveSnapshot = {
      ...baseLive(),
      seq: 8,
      attempt: 2,
      quality_retry_reason: 'Missing prior checkpoint facts.',
      output_text: '',
      output_chars: 0,
      stage: 'reading',
    };
    expect(mergeLiveSnapshot(pass1, pass2)).toEqual(pass2);
  });
});

describe('applyCompactionEvent', () => {
  it('streams thinking and output, then completes with final summary', () => {
    let state: CompactionLiveSnapshot | null = baseLive();
    state = applyCompactionEvent(
      state,
      { type: 'session_summary_progress', session_id: 's1', delta: 'ponder', thinking: true },
      's1',
    );
    expect(state?.stage).toBe('thinking');
    expect(state?.thinking_text).toBe('ponder');

    state = applyCompactionEvent(
      state,
      { type: 'session_summary_progress', session_id: 's1', delta: 'Hello world', thinking: false, words: 2 },
      's1',
    );
    expect(state?.stage).toBe('writing');
    expect(state?.output_text).toBe('Hello world');
    expect(state?.words).toBe(2);

    state = applyCompactionEvent(
      state,
      {
        type: 'compaction_completed',
        session_id: 's1',
        original_message_count: 10,
        compacted_message_count: 4,
        tokens_before: 10_000,
        tokens_after: 3_000,
        summary: 'Final summary',
      },
      's1',
    );
    expect(state?.active).toBe(false);
    expect(state?.status).toBe('completed');
    expect(state?.output_text).toBe('Final summary');
    expect(state?.tokens_after).toBe(3_000);
  });

  it('stops appending text when output_truncated or thinking_truncated is true', () => {
    let state: CompactionLiveSnapshot | null = {
      ...baseLive(),
      thinking_text: 'capped-t',
      thinking_chars: 8,
      thinking_truncated: true,
      output_text: 'capped-o',
      output_chars: 8,
      output_truncated: true,
    };
    state = applyCompactionEvent(
      state,
      { type: 'session_summary_progress', session_id: 's1', delta: 'more', thinking: true },
      's1',
    );
    expect(state?.thinking_text).toBe('capped-t');
    expect(state?.thinking_chars).toBe(12);
    expect(state?.thinking_truncated).toBe(true);

    state = applyCompactionEvent(
      state,
      { type: 'session_summary_progress', session_id: 's1', delta: ' text', thinking: false },
      's1',
    );
    expect(state?.output_text).toBe('capped-o');
    expect(state?.output_chars).toBe(13);
    expect(state?.output_truncated).toBe(true);
  });

  it('discards preview buffers on retry and ignores other sessions', () => {
    let state: CompactionLiveSnapshot | null = baseLive();
    state = applyCompactionEvent(
      state,
      { type: 'session_summary_progress', session_id: 'other', delta: 'ignored', thinking: false },
      's1',
    );
    expect(state?.output_text).toBe('');

    state = applyCompactionEvent(
      state,
      { type: 'session_summary_progress', session_id: 's1', delta: 'draft', thinking: false },
      's1',
    );
    state = applyCompactionEvent(
      state,
      {
        type: 'utility_retry',
        session_id: 's1',
        discard_preview: true,
        attempt: 1,
        max_retries: 3,
        retry_in_seconds: 2,
        error: 'timeout',
      },
      's1',
    );
    expect(state?.output_text).toBe('');
    expect(state?.stage).toBe('reading');
    expect(state?.retry?.error).toBe('timeout');
  });
});

describe('CompactionLiveModal', () => {
  let host: HTMLDivElement;
  let root: Root;

  beforeEach(() => {
    (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
    host = document.createElement('div');
    document.body.appendChild(host);
    root = createRoot(host);
  });

  afterEach(async () => {
    await act(async () => {
      root.unmount();
    });
    host.remove();
  });

  it('fetches live compaction and switches to Reading tab', async () => {
    const api = {
      getCompactionLive: () => Promise.resolve({ live: baseLive() }),
    } as unknown as ApiClient;

    await act(async () => {
      root.render(<CompactionLiveModal api={api} sessionId="session-1" onClose={() => undefined} />);
    });

    expect(document.body.textContent).toContain('Live compaction');
    expect(document.body.textContent).toContain('Reading (2)');
    expect(document.body.textContent).toContain('anthropic/claude');

    const readingTab = Array.from(document.body.querySelectorAll('button')).find((b) =>
      b.textContent?.includes('Reading (2)'),
    );
    expect(readingTab).toBeTruthy();

    await act(async () => {
      readingTab?.click();
    });

    expect(document.body.textContent).toContain('old question');
    expect(document.body.textContent).toContain('Previous checkpoint');
  });

  it('renders error, empty, failed, stopped, completed, and quality-retry states', async () => {
    const errorApi = {
      getCompactionLive: () => Promise.reject(new Error('network down')),
    } as unknown as ApiClient;
    await act(async () => {
      root.render(<CompactionLiveModal api={errorApi} sessionId="s-err" onClose={() => undefined} />);
    });
    expect(document.body.textContent).toContain('network down');

    const emptyApi = {
      getCompactionLive: () => Promise.resolve({ live: null }),
    } as unknown as ApiClient;
    await act(async () => {
      root.render(<CompactionLiveModal api={emptyApi} sessionId="s-empty" onClose={() => undefined} />);
    });
    expect(document.body.textContent).toContain('No active or recent compaction found');

    const failedApi = {
      getCompactionLive: () =>
        Promise.resolve({ live: { ...baseLive(), active: false, status: 'failed', error: 'model crashed' } }),
    } as unknown as ApiClient;
    await act(async () => {
      root.render(<CompactionLiveModal api={failedApi} sessionId="s-fail" onClose={() => undefined} />);
    });
    expect(document.body.textContent).toContain('Failed');
    expect(document.body.textContent).toContain('model crashed');

    const stoppedApi = {
      getCompactionLive: () =>
        Promise.resolve({ live: { ...baseLive(), active: false, status: 'stopped' } }),
    } as unknown as ApiClient;
    await act(async () => {
      root.render(<CompactionLiveModal api={stoppedApi} sessionId="s-stop" onClose={() => undefined} />);
    });
    expect(document.body.textContent).toContain('Stopped');

    const completedApi = {
      getCompactionLive: () =>
        Promise.resolve({
          live: {
            ...baseLive(),
            active: false,
            status: 'completed',
            attempt: 2,
            quality_retry_reason: 'Missing key facts',
            output_text: 'Complete summary',
            output_chars: 16,
            words: 2,
            tokens_after: 4_000,
          },
        }),
    } as unknown as ApiClient;
    await act(async () => {
      root.render(<CompactionLiveModal api={completedApi} sessionId="s-done" onClose={() => undefined} />);
    });
    expect(document.body.textContent).toContain('Completed');
    expect(document.body.textContent).toContain('Attempt 2');
    expect(document.body.textContent).toContain('Missing key facts');
    expect(document.body.textContent).toContain('Complete summary');
  });
});
