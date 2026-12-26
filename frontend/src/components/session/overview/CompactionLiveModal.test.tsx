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
import { applyCompactionEvent } from './compactionLiveState';

const baseLive = (): CompactionLiveSnapshot => ({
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
});
