import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ActivitySource } from '../../session/activity';
import { SessionStore } from '../../session/sessionStore';
import { initialSessionState, type TranscriptItem } from '../../session/state';
import { ActivityLine } from './ActivityLine';
import { SessionStoreContext, Transcript } from './Transcript';

const NOW = 2_000_000;

function source(over: Partial<ActivitySource> = {}): ActivitySource {
  return { ...initialSessionState('s'), lastEventAt: NOW, turnStartedAt: NOW, ...over };
}

const runningBash: TranscriptItem = {
  kind: 'assistant',
  key: 'a',
  messageId: 'm',
  content: 'Writing backend module.',
  thinking: null,
  thinkingDone: true,
  tools: [{ callId: 'c', name: 'Bash', args: { command: 'cargo test' }, output: null, isError: false, completed: false, startedAt: NOW - 63_000 }],
  streaming: true,
  startedAt: NOW - 70_000,
  durationMs: null,
};

describe('ActivityLine', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(NOW);
  });
  afterEach(() => vi.useRealTimers());

  it('shows the running tool with its elapsed time', () => {
    const html = renderToStaticMarkup(<ActivityLine source={source({ items: [runningBash] })} running />);
    expect(html).toContain('data-kind="tool"');
    expect(html).toContain('Running command · cargo test…');
    expect(html).toContain('1m 03s');
    expect(html).toContain('pulse-dot');
  });

  it('says the agent is alive but quiet', () => {
    const html = renderToStaticMarkup(<ActivityLine source={source({ lastEventAt: NOW - 45_000, phase: { kind: 'writing', since: NOW - 50_000 } })} running />);
    expect(html).toContain('Working · no output for 45s…');
    expect(html).not.toContain('shimmer-text');
  });

  it('renders nothing when the turn is idle', () => {
    expect(renderToStaticMarkup(<ActivityLine source={source()} running={false} />)).toBe('');
  });

  it('shows running background processes while the turn is idle', () => {
    const process = {
      id: 'bp_1', session_id: 's', engine: 'native' as const, command: 'npm run dev', cwd: null, status: 'running' as const,
      exit_code: null, pid: 1, started_at: new Date(NOW - 372_000).toISOString(), ended_at: null, log_path: '/l',
      killable: true, detached: false, tool_call_id: null,
    };
    const html = renderToStaticMarkup(<ActivityLine source={source({ processes: [process] })} running={false} />);
    expect(html).toContain('data-kind="background"');
    expect(html).toContain('1 background process running · npm run dev');
    expect(html).toContain('6m 12s');
    expect(html).not.toContain('shimmer-text');
  });

  it('is pinned after the last transcript item while running', () => {
    const phase = { kind: 'preparing' as const, since: NOW - 40_000, callId: 'w', tool: 'Write' };
    const items: TranscriptItem[] = [{ ...runningBash, tools: [] }];
    const html = renderToStaticMarkup(
      <Transcript items={items} running retry={null} loaded activity={source({ items, phase })} />,
    );
    expect(html.indexOf('Writing backend module.')).toBeLessThan(html.indexOf('data-testid="activity-line"'));
    expect(html).toContain('Preparing Write…');
    expect(html).toContain('40s');
    expect(html).not.toContain('Working…</div>');
  });

  it('renders Compacting context as a clickable button even when compacting comes from props alongside SessionStoreContext', () => {
    const store = new SessionStore('s1');
    const onOpenCompaction = vi.fn();
    const html = renderToStaticMarkup(
      <SessionStoreContext.Provider value={store}>
        <ActivityLine
          source={source({ compacting: true, phase: { kind: 'compacting', since: NOW - 15_000 } })}
          running
          onOpenCompaction={onOpenCompaction}
        />
      </SessionStoreContext.Provider>,
    );
    expect(html).toContain('data-kind="compacting"');
    expect(html).toContain('<button');
    expect(html).toContain('aria-label="Inspect live compaction"');
    expect(html).toContain('Compacting context…');
  });
});
