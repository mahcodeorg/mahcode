import { describe, expect, it } from 'vitest';
import type { BotContextTrigger } from '../api/botContext';
import type { MessageRecord, SystemEvent } from '../api/types';
import { stepsLinger } from './compactionSteps';
import { sessionReducer } from './reducer';
import { initialSessionState, type SessionViewState } from './state';

const ids = { session_id: 's1', bot_id: 'b1' };
const compaction: SystemEvent = { type: 'compaction_started', session_id: 's1' };
const ready: SystemEvent = { type: 'compaction_summary_ready', session_id: 's1' };
const completed: SystemEvent = {
  type: 'compaction_completed',
  session_id: 's1',
  tokens_before: 100,
  tokens_after: 10,
  original_message_count: 9,
  compacted_message_count: 2,
  summary: 'sum',
};
const started = (trigger: BotContextTrigger = 'compaction', holds = true): SystemEvent => ({
  type: 'bot_context_update_started',
  trigger,
  holds_chat: holds,
  ...ids,
});
const progress = (trigger: BotContextTrigger = 'compaction'): SystemEvent => ({
  type: 'bot_context_progress',
  trigger,
  holds_chat: true,
  stage: 'extracting',
  chunk: 2,
  chunks: 5,
  ...ids,
});
const finished = (ok = true, trigger: BotContextTrigger = 'compaction'): SystemEvent => ({
  type: 'bot_context_update_finished',
  trigger,
  holds_chat: true,
  ok,
  added: 1,
  updated: 0,
  archived: 0,
  version: 2,
  error: ok ? null : 'boom',
  ...ids,
});

const loaded = (running = false): SessionViewState => ({ ...initialSessionState('s1'), loaded: true, running });
const run = (events: SystemEvent[], state = loaded(true)) =>
  events.reduce((s, event) => sessionReducer(s, { type: 'event', event, now: 1000 }), state);
const status = (state: SessionViewState, updating: boolean, lastError: string | null = null) =>
  sessionReducer(state, {
    type: 'context_status',
    updating,
    lastError,
    seen: state.compactionSteps?.context ?? null,
  });

describe('compaction steps', () => {
  it('tracks the context step with its stage and part', () => {
    const state = run([compaction, started(), progress()]);
    expect(state.compactionSteps).toMatchObject({
      summary: 'running',
      context: { status: 'running', stage: 'extracting', chunk: 2, chunks: 5 },
    });
  });

  it('shows the summary done, still locked, until compaction completes', () => {
    let state = run([compaction, started(), ready]);
    expect(state.compacting).toBe(true);
    expect(state.compactionSteps).toMatchObject({ summary: 'done', context: { status: 'running' } });
    state = run([finished(), completed], state);
    expect(state.compacting).toBe(false);
    expect(state.compactionSteps).toBeNull();
  });

  it('never locks the chat for a run no compaction waits for', () => {
    const late = run([compaction, completed, started('compaction', false)]);
    expect(late.compacting).toBe(false);
    expect(late.compactionSteps).toBeNull();
    expect(late.ignoringCompactionContext).toBe(true);
    const mid = run([
      {
        type: 'bot_context_progress',
        trigger: 'compaction',
        holds_chat: false,
        stage: 'extracting',
        chunk: 1,
        chunks: 2,
        ...ids,
      },
    ], late);
    expect(mid.compacting).toBe(false);
    expect(mid.compactionSteps).toBeNull();
    const after = run([
      {
        type: 'bot_context_update_finished',
        trigger: 'compaction',
        holds_chat: false,
        ok: true,
        added: 1,
        updated: 0,
        archived: 0,
        version: 2,
        error: null,
        ...ids,
      },
    ], mid);
    expect(after.ignoringCompactionContext).toBe(false);
    expect(after.compactionSteps).toBeNull();
    // While the chat is compacting anyway, its step is still shown.
    expect(run([compaction, started('compaction', false)]).compactionSteps?.context?.status).toBe('running');
  });

  it('copes with a missed summary_ready', () => {
    const state = run([compaction, started(), finished(), completed]);
    expect(state.compacting).toBe(false);
    expect(state.compactionSteps).toBeNull();
  });

  it('handles the context finishing before the summary', () => {
    const state = run([compaction, started(), finished()]);
    expect(state.compacting).toBe(true);
    expect(state.compactionSteps).toMatchObject({ summary: 'running', context: { status: 'done' } });
  });

  it('lingers only for a failed context step, until dismissed', () => {
    const state = run([compaction, started(), finished(false), completed]);
    expect(state.compacting).toBe(false);
    expect(stepsLinger(state.compactionSteps)).toBe(true);
    expect(sessionReducer(state, { type: 'dismiss_compaction_steps' }).compactionSteps).toBeNull();
  });

  it.each(['hourly', 'manual'] as const)('a %s update shows no card and never marks the session busy', (trigger) => {
    for (const before of [loaded(), loaded(true)]) {
      expect(run([started(trigger), progress(trigger), finished(false, trigger)], before)).toBe(before);
    }
  });

  it('waits out an hourly job that was running when the compaction started', () => {
    let state = run([compaction, progress('hourly'), finished(true, 'hourly')]);
    expect(state.compactionSteps?.context).toBeNull();
    state = run([started(), progress()], state);
    expect(state.compactionSteps?.context?.status).toBe('running');
  });

  it('joins a compaction whose start was missed, only while the session runs', () => {
    for (const event of [started(), progress(), ready]) {
      expect(run([event]).compacting).toBe(true);
      expect(run([event], loaded())).toMatchObject({ compacting: false, compactionSteps: null });
    }
    expect(run([ready]).compactionSteps).toEqual({ summary: 'done', context: null });
  });

  it('ignores another session', () => {
    const other = { ...started(), session_id: 's2' } as SystemEvent;
    const state = run([compaction]);
    expect(run([other], state)).toBe(state);
  });

  it('settles a step whose finish was missed from `updating`', () => {
    const state = run([compaction, started()]);
    expect(status(state, true)).toBe(state);
    expect(status(state, false).compactionSteps?.context?.status).toBe('done');
    expect(status(state, false, 'boom').compactionSteps?.context?.status).toBe('failed');
  });

  it('never takes `updating` alone for the compaction step', () => {
    const state = run([compaction]);
    expect(status(state, true)).toBe(state);
    expect(status(state, false)).toBe(state);
  });

  it('ignores an answer that predates the latest event', () => {
    const state = run([compaction, started()]);
    const stale = sessionReducer(state, { type: 'context_status', updating: false, lastError: null, seen: null });
    expect(stale).toBe(state);
  });

  it('drops the card when compaction fails or stops', () => {
    const failed = run([compaction, started(), { type: 'error_occurred', session_id: 's1', message: 'no model' }]);
    expect(failed.compactionSteps).toBeNull();
    const stopped = run([compaction, started(), { type: 'session_status_changed', session_id: 's1', status: 'idle' }]);
    expect(stopped.compactionSteps).toBeNull();
  });

  describe('across a re-fetch', () => {
    const running = { id: 's1', status: 'running' } as never;
    const idle = { id: 's1', status: 'idle' } as never;
    const marker = {
      id: 'm1',
      role: 'system',
      content: '[mahcode:bot-checkpoint] x',
      created_at: '2026-12-23T10:00:00Z',
    } as MessageRecord;
    const hydrate = (state: SessionViewState, messages: MessageRecord[] = [], record = running) =>
      sessionReducer(state, { type: 'hydrate', messages, session: record, now: 2000 });

    it('keeps both steps while still compacting', () => {
      const state = hydrate(run([compaction, started(), progress(), ready]));
      expect(state.compacting).toBe(true);
      expect(state.compactionSteps).toMatchObject({ summary: 'done', context: { stage: 'extracting' } });
    });

    it('settles a missed finish once history shows the checkpoint', () => {
      const state = hydrate(run([compaction, started()]), [marker], idle);
      expect(state.compacting).toBe(false);
      expect(stepsLinger(state.compactionSteps)).toBe(false);
      expect(stepsLinger(status(state, false, 'boom').compactionSteps)).toBe(true);
      // A later job running by then is not this compaction's.
      expect(status(state, true).compactionSteps).toBeNull();
    });

    it('keeps a failure that was already seen', () => {
      const state = hydrate(run([compaction, started(), finished(false)]), [marker], idle);
      expect(stepsLinger(state.compactionSteps)).toBe(true);
    });

    it('drops the steps when the session stopped without a checkpoint', () => {
      expect(hydrate(run([compaction, started()]), [], idle).compactionSteps).toBeNull();
    });
  });

  describe('skipped summary (no-op /compact with Bot Context)', () => {
    const bgProgress = (chunk = 1, chunks = 3): SystemEvent => ({
      type: 'bot_context_progress',
      trigger: 'compaction',
      holds_chat: false,
      stage: 'extracting',
      chunk,
      chunks,
      ...ids,
    });
    const bgFinished = (ok = true): SystemEvent => ({
      type: 'bot_context_update_finished',
      trigger: 'compaction',
      holds_chat: false,
      ok,
      added: 1,
      updated: 0,
      archived: 0,
      version: 2,
      error: ok ? null : 'boom',
      ...ids,
    });

    it('creates skipped-summary steps without locking the chat', () => {
      let state = run([started('compaction', false), bgProgress(1, 3)], loaded(false));
      expect(state.compacting).toBe(false);
      expect(state.compactionSteps).toEqual({
        summary: 'skipped',
        context: { status: 'running', stage: 'extracting', chunk: 1, chunks: 3 },
      });
      expect(stepsLinger(state.compactionSteps)).toBe(true);

      state = run([bgFinished(true)], state);
      expect(state.compacting).toBe(false);
      expect(state.compactionSteps?.summary).toBe('skipped');
      expect(state.compactionSteps?.context?.status).toBe('done');
      expect(stepsLinger(state.compactionSteps)).toBe(true);
    });

    it('clears a finished skipped-summary card on local_send, but keeps a running one', () => {
      const running = run([started('compaction', false)], loaded(false));
      const afterSendRunning = sessionReducer(running, {
        type: 'local_send',
        messageId: 'm-new',
        text: 'keep going',
        now: 2000,
      });
      expect(afterSendRunning.compactionSteps?.summary).toBe('skipped');
      expect(afterSendRunning.compactionSteps?.context?.status).toBe('running');

      const done = run([bgFinished(true)], running);
      const afterSendDone = sessionReducer(done, {
        type: 'local_send',
        messageId: 'm-new-2',
        text: 'next message',
        now: 3000,
      });
      expect(afterSendDone.compactionSteps).toBeNull();
    });
  });
});
