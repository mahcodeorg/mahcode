import { describe, expect, it } from 'vitest';
import type { MessageRecord, ServerMessage, SessionRecord, SystemEvent, TokenUsage } from '../api/types';
import { sessionReducer, type SessionAction } from './reducer';
import { initialSessionState, type SessionViewState } from './state';

const usage = (input: number): TokenUsage => ({
  input_tokens: input,
  output_tokens: 0,
  reasoning_tokens: 0,
  cache_read_tokens: 0,
  cache_write_tokens: 0,
});
const msg = (id: string, role: string, content = id, token_usage?: TokenUsage) =>
  ({ id, session_id: 's1', role, content, token_usage, tool_calls: [], created_at: '2026-12-23T00:00:00Z' }) as unknown as MessageRecord;
const divider = (id: string) => msg(id, 'system', '[mahcode:bot-checkpoint] Context compacted\n\nsummary');
const record = (status: string, extra: Partial<SessionRecord> = {}) => ({ id: 's1', status, ...extra }) as SessionRecord;

const history = [msg('m1', 'user'), msg('a1', 'assistant')];
const hydrate = (messages = history, session = record('running'), now = 100): SessionAction => ({
  type: 'hydrate',
  messages,
  session,
  now,
});
const event = (body: object): SessionAction => ({
  type: 'server',
  message: { kind: 'event', session_id: 's1', ...body } as unknown as ServerMessage & SystemEvent,
  now: 50,
});
const progress = (delta: string) => event({ type: 'session_summary_progress', delta, thinking: false });
const run = (...actions: SessionAction[]): SessionViewState =>
  actions.reduce(sessionReducer, initialSessionState('s1'));

const compacting = [hydrate(), event({ type: 'compaction_started' }), progress('Sum')];
const handoff = { model: 'p/m', override_current: false };

describe('compaction across a re-fetch', () => {
  it('keeps the card, its text and the lock while the session runs', () => {
    const state = run(...compacting, hydrate(), progress('mary'));
    expect(state).toMatchObject({ compacting: true, compactingSince: 50 });
    expect(state.summaryProgress).toMatchObject({ writing: true });
  });

  it('drops them when the session is no longer running', () => {
    const state = run(...compacting, hydrate(history, record('idle')));
    expect(state).toMatchObject({ compacting: false, compactingSince: null, summaryProgress: null });
  });

  it('drops them when history shows it finished, although a new turn runs', () => {
    const state = run(...compacting, hydrate([...history, divider('d1'), msg('m2', 'user')]));
    expect(state).toMatchObject({ compacting: false, summaryProgress: null });
  });

  it('is not fooled by the divider of an earlier compaction', () => {
    const earlier = [...history, divider('d0')];
    const state = run(hydrate(earlier), event({ type: 'compaction_started' }), hydrate(earlier));
    expect(state.compacting).toBe(true);
    expect(run(...compacting, hydrate([divider('d0'), ...history])).compacting).toBe(true);
  });

  it('ends on a replayed completion, and on turn end if nothing else told', () => {
    const done = event({ type: 'compaction_completed', tokens_before: 9, tokens_after: 3 });
    expect(run(...compacting, hydrate(), done)).toMatchObject({ compacting: false, summaryProgress: null });
    const ended = run(...compacting, hydrate(), event({ type: 'turn_completed', duration_ms: 1 }));
    expect(ended).toMatchObject({ compacting: false, summaryProgress: null });
  });

  it('hydrates and resyncs compacting state directly from session.compacting', () => {
    const changedAt = '2026-12-23T00:01:00Z';
    const expectedSince = Date.parse(changedAt);
    const hydrated = run(hydrate(history, record('running', { compacting: true, status_changed_at: changedAt }), 500));
    expect(hydrated).toMatchObject({
      compacting: true,
      compactingSince: expectedSince,
      phase: { kind: 'compacting', since: expectedSince },
    });

    // Re-fetch when daemon still reports compacting keeps compacting true even without a WS event.
    const resynced = run(
      hydrate(history, record('running'), 100),
      hydrate(history, record('running', { compacting: true, status_changed_at: changedAt }), 500),
    );
    expect(resynced).toMatchObject({
      compacting: true,
      compactingSince: expectedSince,
      phase: { kind: 'compacting', since: expectedSince },
    });

    // Preserves previous.compactingSince across subsequent resyncs.
    const kept = run(
      hydrate(history, record('running', { compacting: true, status_changed_at: changedAt }), 500),
      hydrate(history, record('running', { compacting: true, status_changed_at: '2026-12-23T00:02:00Z' }), 900),
    );
    expect(kept.compacting).toBe(true);
    expect(kept.compactingSince).toBe(expectedSince);
    expect(kept.phase).toEqual({ kind: 'compacting', since: expectedSince });
  });
});

describe('handoff and migration previews across a re-fetch', () => {
  const started = [
    hydrate(history, record('idle')),
    event({ type: 'session_handoff_started', ...handoff }),
    progress('Brief'),
  ];

  it('keeps the preview while the same handoff is active', () => {
    const state = run(...started, hydrate(history, record('idle', { handoff })), progress('ing'));
    expect(state.summaryProgress).toMatchObject({ writing: true });
    const finished = event({ type: 'session_handoff_finished' });
    expect(run(...started, hydrate(history, record('idle', { handoff })), finished).summaryProgress).toBeNull();
  });

  it('drops it when the handoff ended or changed', () => {
    expect(run(...started, hydrate(history, record('idle'))).summaryProgress).toBeNull();
    const other = { ...handoff, model: 'p/other' };
    expect(run(...started, hydrate(history, record('idle', { handoff: other }))).summaryProgress).toBeNull();
  });

  it('keeps the preview of the same migration', () => {
    const migration = {
      from: 'a', from_key: 'a', to: 'b', to_key: 'b', model: null, strategy: 'full', summary_model: null, headline: 'h',
    };
    const begin = event({ type: 'session_migration_started', ...migration });
    const state = run(hydrate(history, record('idle')), begin, progress('x'), hydrate(history, record('idle', { migration })));
    expect(state.summaryProgress).toMatchObject({ writing: true });
  });
});

describe('other live state across a re-fetch', () => {
  it('does not shrink usage totals or blank the context gauge', () => {
    const state = run(hydrate([msg('a0', 'assistant', 'x', usage(500))]), hydrate(history));
    expect(state.usage.input_tokens).toBe(500);
    expect(state.lastInputTokens).toBe(500);
  });

  it('keeps a retry notice only until its retry is due', () => {
    const retry = event({ type: 'provider_retry', message_id: 'a2', attempt: 1, max_retries: 3, error: 'busy', retry_in_seconds: 60 });
    expect(run(hydrate(), retry, hydrate(history, record('running'), 1_000)).retry?.error).toBe('busy');
    expect(run(hydrate(), retry, hydrate(history, record('running'), 90_000)).retry).toBeNull();
    expect(run(hydrate(), retry, hydrate(history, record('idle'), 1_000)).retry).toBeNull();
  });
});

describe('a bot compaction opened midway', () => {
  const completed = event({
    type: 'compaction_completed',
    tokens_before: 10,
    tokens_after: 1,
    original_message_count: 2,
    compacted_message_count: 1,
    summary: 'sum',
  });
  const background = event({
    type: 'bot_context_progress',
    bot_id: 'b1',
    trigger: 'idle',
    stage: 'extracting',
    chunk: 1,
    chunks: 2,
  });
  const reloaded = hydrate(history, record('running', { compacting: true }));

  it('locks from the fetched record', () => {
    expect(run(reloaded).compacting).toBe(true);
  });

  it('unlocks on completion, and a background update does not lock again', () => {
    expect(run(reloaded, completed, background).compacting).toBe(false);
  });
});
