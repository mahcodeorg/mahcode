import { describe, expect, it } from 'vitest';
import type { PermissionRequestedMessage, SystemEvent } from '../api/types';
import { deriveActivity, nextPhase, QUIET_AFTER_MS, type ActivitySource } from './activity';
import { sessionReducer } from './reducer';
import { initialSessionState, type AssistantItem, type SessionViewState, type ToolCard } from './state';

const SID = 'sess-1';
const MID = 'msg-1';
const T0 = 1_000_000;

function card(over: Partial<ToolCard> = {}): ToolCard {
  return { callId: 'c1', name: 'Bash', args: { command: 'cargo test' }, output: null, isError: false, completed: false, startedAt: T0, ...over };
}

function assistant(over: Partial<AssistantItem> = {}): AssistantItem {
  return {
    kind: 'assistant',
    key: 'a',
    messageId: MID,
    content: '',
    thinking: null,
    thinkingDone: false,
    tools: [],
    streaming: true,
    startedAt: T0,
    durationMs: null,
    ...over,
  };
}

function source(over: Partial<ActivitySource> = {}): ActivitySource {
  return { ...initialSessionState(SID), lastEventAt: T0, turnStartedAt: T0, ...over };
}

function running(): SessionViewState {
  return sessionReducer(initialSessionState(SID), { type: 'local_send', messageId: 'u1', text: 'go', now: T0 });
}

function apply(state: SessionViewState, event: SystemEvent, now: number): SessionViewState {
  return sessionReducer(state, { type: 'event', event, now });
}

describe('nextPhase', () => {
  it('tracks thinking, writing and pending tool calls, keeping the phase start', () => {
    const thinking = nextPhase(null, { type: 'thinking_delta', session_id: SID, message_id: MID, delta: 'h' }, true, T0);
    expect(thinking).toEqual({ kind: 'thinking', since: T0 });
    expect(nextPhase(thinking, { type: 'thinking_delta', session_id: SID, message_id: MID, delta: 'm' }, true, T0 + 5)).toBe(thinking);
    const writing = nextPhase(thinking, { type: 'token_delta', session_id: SID, message_id: MID, delta: 'x' }, true, T0 + 9);
    expect(writing).toEqual({ kind: 'writing', since: T0 + 9 });
    const pending = { type: 'tool_call_pending', session_id: SID, message_id: MID, call_id: 'c9', tool_name: 'Edit' } as const;
    expect(nextPhase(writing, pending, true, T0 + 20)).toEqual({ kind: 'preparing', since: T0 + 20, callId: 'c9', tool: 'Edit' });
  });

  it('waits for the model after a tool result and clears once the turn stops', () => {
    const done = { type: 'tool_completed', session_id: SID, message_id: MID, call_id: 'c1', is_error: false } as const;
    expect(nextPhase(null, done, true, T0)).toEqual({ kind: 'model', since: T0 });
    expect(nextPhase({ kind: 'writing', since: T0 }, done, false, T0)).toBeNull();
  });
});

describe('reducer phase tracking', () => {
  it('a pending call becomes a timed running tool card', () => {
    let state = running();
    expect(state.phase).toEqual({ kind: 'model', since: T0 });
    state = apply(state, { type: 'tool_call_pending', session_id: SID, message_id: MID, call_id: 'c1', tool_name: 'Write' }, T0 + 1000);
    expect(deriveActivity(state, true, T0 + 41_000)).toMatchObject({ kind: 'preparing', label: 'Preparing Write', since: T0 + 1000 });
    state = apply(state, { type: 'tool_started', session_id: SID, message_id: MID, call_id: 'c1', tool_name: 'Write', arguments: { file_path: 'src/a.rs' } }, T0 + 42_000);
    expect(state.phase).toBeNull();
    expect(state.lastEventAt).toBe(T0 + 42_000);
    expect(deriveActivity(state, true, T0 + 43_000)).toMatchObject({ kind: 'tool', label: 'Running Write', detail: 'src/a.rs', since: T0 + 42_000 });
  });

  it('events for other sessions do not count as activity', () => {
    const state = apply(running(), { type: 'token_delta', session_id: 'other', message_id: MID, delta: 'x' }, T0 + 5);
    expect(state.lastEventAt).toBe(T0);
  });
});

describe('deriveActivity', () => {
  it('is null when idle', () => {
    expect(deriveActivity(source(), false, T0)).toBeNull();
  });

  it('labels thinking and writing with a token estimate once the step is long', () => {
    const items = [assistant({ thinking: 'x'.repeat(2000) })];
    expect(deriveActivity(source({ items, phase: { kind: 'thinking', since: T0 } }), true, T0 + 12_000)).toEqual({
      kind: 'thinking',
      label: 'Thinking',
      since: T0,
      tokens: 500,
    });
    const writing = deriveActivity(source({ items: [assistant({ content: 'short' })], phase: { kind: 'writing', since: T0 } }), true, T0);
    expect(writing).toMatchObject({ kind: 'writing', label: 'Writing response', tokens: undefined });
  });

  it('reports a quiet stream after the threshold, but never while a tool runs', () => {
    const quiet = deriveActivity(source({ phase: { kind: 'writing', since: T0 } }), true, T0 + 45_000);
    expect(quiet).toEqual({ kind: 'quiet', label: 'Working', detail: 'no output for 45s', since: null });
    expect(deriveActivity(source({ phase: { kind: 'model', since: T0 } }), true, T0 + QUIET_AFTER_MS - 1)?.kind).toBe('working');
    const tool = deriveActivity(source({ items: [assistant({ tools: [card()] })] }), true, T0 + 63_000);
    expect(tool).toEqual({ kind: 'tool', label: 'Running command', detail: 'cargo test', since: T0, cards: [card()] });
  });

  it('a long pending tool call stays "Preparing" instead of quiet', () => {
    const phase = { kind: 'preparing', since: T0, callId: 'c1', tool: 'edit' } as const;
    expect(deriveActivity(source({ phase }), true, T0 + 90_000)).toMatchObject({ kind: 'preparing', label: 'Preparing Edit' });
  });

  it('summarizes several running tools and foreground subagents', () => {
    const many = [card(), card({ callId: 'c2', name: 'read', args: { path: 'a.ts' }, startedAt: T0 - 500 })];
    expect(deriveActivity(source({ items: [assistant({ tools: many })] }), true, T0)).toEqual({
      kind: 'tool',
      label: 'Running 2 tools',
      detail: 'command, Read',
      since: T0 - 500,
      cards: expect.any(Array),
    });
    const agent = card({ name: 'Agent', args: { subagent_type: 'planner', prompt: 'p' } });
    expect(deriveActivity(source({ items: [assistant({ tools: [agent] })] }), true, T0)).toMatchObject({
      kind: 'subagent',
      label: 'Waiting for subagent planner',
    });
  });

  it('ignores a background spawn of an earlier turn, but not a call still without a result', () => {
    const user = { kind: 'user' as const, key: 'u2', text: 'next' };
    const spawned = [assistant({ tools: [card({ output: 'spawned' })] }), user];
    expect(deriveActivity(source({ items: spawned, phase: { kind: 'model', since: T0 } }), true, T0)?.kind).toBe('working');
    const open = [assistant({ tools: [card()] }), user];
    expect(deriveActivity(source({ items: open, phase: { kind: 'model', since: T0 } }), true, T0)?.kind).toBe('tool');
  });

  it('background subagents show only when the parent itself is not streaming', () => {
    const subagents = { k: { sessionId: 'k', agent: 'reviewer', status: 'running' as const, startedAt: T0 } };
    expect(deriveActivity(source({ subagents, phase: { kind: 'writing', since: T0 } }), true, T0)?.kind).toBe('writing');
    expect(deriveActivity(source({ subagents, phase: { kind: 'model', since: T0 } }), true, T0)).toMatchObject({
      kind: 'subagent',
      label: 'Waiting for subagent reviewer',
    });
  });

  it('blocked states win: approval, question, compaction, retry', () => {
    const permission = { tool_name: 'shell', request_id: 'r' } as PermissionRequestedMessage;
    const busy = { items: [assistant({ tools: [card()] })] };
    expect(deriveActivity(source({ ...busy, permissions: [permission] }), true, T0)).toMatchObject({ kind: 'approval', label: 'Waiting for approval', detail: 'Command' });
    expect(deriveActivity(source({ compacting: true, phase: { kind: 'compacting', since: T0 } }), true, T0)).toMatchObject({ kind: 'compacting', since: T0 });
    const retry = { attempt: 2, maxRetries: 10, error: 'HTTP 429 Too Many Requests', retryInSeconds: 8, at: T0 };
    expect(deriveActivity(source({ ...busy, retry }), true, T0 + 3000)).toMatchObject({
      kind: 'retry',
      label: 'Retrying (rate limit)',
      detail: 'attempt 2/10 in 5s',
    });
  });
});

describe('background process activity', () => {
  const bp = (id: string, status: 'running' | 'exited', startedAt: number, command = `cmd ${id}`) => ({
    id,
    session_id: SID,
    engine: 'native' as const,
    command,
    cwd: null,
    status,
    exit_code: status === 'exited' ? 0 : null,
    pid: 1,
    started_at: new Date(startedAt).toISOString(),
    ended_at: null,
    log_path: '/l',
    killable: true,
    detached: false,
    tool_call_id: null,
  });

  it('is null when idle without running processes', () => {
    expect(deriveActivity(source(), false, T0)).toBeNull();
    expect(deriveActivity(source({ processes: [bp('a', 'exited', T0)] }), false, T0)).toBeNull();
  });

  it('reports running processes with the newest command while idle', () => {
    const activity = deriveActivity(
      source({ processes: [bp('a', 'running', T0, 'npm run dev'), bp('b', 'running', T0 + 5000, 'cargo watch\n-x test'), bp('c', 'exited', T0 + 9000)] }),
      false,
      T0 + 10_000,
    );
    expect(activity).toEqual({ kind: 'background', label: '2 background processes running', detail: 'cargo watch', since: T0 + 5000, processes: expect.any(Array) });
    expect(deriveActivity(source({ processes: [bp('a', 'running', T0)] }), false, T0)!.label).toBe('1 background process running');
  });

  it('turn activity wins while a turn runs', () => {
    const activity = deriveActivity(source({ processes: [bp('a', 'running', T0)] }), true, T0 + 1000);
    expect(activity?.kind).not.toBe('background');
  });
});
