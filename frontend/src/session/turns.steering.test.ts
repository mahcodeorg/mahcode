import { describe, expect, it } from 'vitest';
import type { MessageRecord, SystemEvent, ToolCallRecord } from '../api/types';
import { toolKind, selectRenderer } from '../components/session/tools/registry';
import { toolLineLabel } from '../components/session/tools/toolLineLabel';
import { hydrateSession } from './hydrate';
import { sessionChanges } from './overviewModel';
import { applyEvent, sessionReducer } from './reducer';
import { initialSessionState, type SessionViewState, type ToolCard } from './state';
import { projectTurns } from './turns';

const SKIPPED = 'tool execution skipped due to user steering';
const CANCELLED = 'interrupted by user steering';
const EDIT = { path: 'a.ts', old_string: 'a', new_string: 'b' };

function record(id: string, role: MessageRecord['role'], content: string, calls?: ToolCallRecord[]): MessageRecord {
  return {
    id,
    session_id: 's1',
    role,
    content,
    thinking: null,
    token_usage: null,
    created_at: '2026-01-01T00:00:00Z',
    ...(calls ? { tool_calls: calls } : {}),
  };
}

function call(id: string, result: string, isError: boolean, name = 'edit'): ToolCallRecord {
  return {
    id,
    session_id: 's1',
    message_id: 'a1',
    tool_name: name,
    arguments: EDIT,
    result,
    is_error: isError,
    duration_ms: null,
    created_at: '2026-01-01T00:00:00Z',
  };
}

const hydrate = (messages: MessageRecord[]): SessionViewState =>
  hydrateSession('s1', messages, null, initialSessionState('s1'), 1000);

/** The same turn as `history`, built from live events and a steer. */
function live(result: string, isError: boolean): SessionViewState {
  const base = { session_id: 's1', message_id: 'a1', call_id: 'c1' };
  const events = [
    { type: 'user_message_added', session_id: 's1', message_id: 'u1', content: 'go' },
    { type: 'tool_started', ...base, tool_name: 'edit', arguments: EDIT },
    { type: 'tool_completed', ...base, is_error: isError, output: result },
    { type: 'user_message_added', session_id: 's1', message_id: 'u2', content: 'wait' },
    { type: 'token_delta', session_id: 's1', message_id: 'a2', delta: 'Done.' },
    { type: 'turn_completed', session_id: 's1', message_id: 'a2' },
  ] as unknown as SystemEvent[];
  return events.reduce<SessionViewState>((state, event) => applyEvent(state, event, 1000), {
    ...initialSessionState('s1'),
    loaded: true,
  });
}

const history = (result: string, isError: boolean) => [
  record('u1', 'user', 'go'),
  record('a1', 'assistant', '', [call('c1', result, isError)]),
  record('u2', 'user', 'wait'),
  record('a2', 'assistant', 'Done.'),
];

const tool = (state: SessionViewState): ToolCard => {
  const item = state.items.find((i) => i.kind === 'assistant' && i.tools.length > 0);
  if (item?.kind !== 'assistant') throw new Error('no tool');
  return item.tools[0]!;
};

const statuses = (state: SessionViewState) => projectTurns(state.items).map((t) => t.status);

describe('turns cut short by a steer', () => {
  it.each([
    [SKIPPED, 'skipped'],
    [CANCELLED, 'interrupted'],
  ])('shows "%s" as a neutral call, live and hydrated', (result, steered) => {
    for (const state of [live(result, true), hydrate(history(result, true))]) {
      expect(statuses(state)).toEqual(['completed', 'completed']);
      const card = tool(state);
      expect(card).toMatchObject({ isError: false, interrupted: true, steered, output: result });
      expect(toolKind(selectRenderer(card.name, card.args), card.name, card.steered)).toBe('quiet');
      expect(toolLineLabel(card).verb.toLowerCase()).toBe(steered);
      expect(sessionChanges(state.items).edits).toBe(0);
    }
  });

  it('is not failed after a real tool error, and the card stays an error', () => {
    for (const state of [live('ENOENT', true), hydrate(history('ENOENT', true))]) {
      expect(statuses(state)).toEqual(['completed', 'completed']);
      expect(tool(state).isError).toBe(true);
    }
  });

  it('leaves a successful result with the same text alone', () => {
    expect(tool(hydrate(history(SKIPPED, false))).steered).toBeUndefined();
  });
});

describe('real failures', () => {
  const failed = [record('u1', 'user', 'go'), record('a1', 'assistant', '', [call('c1', 'ENOENT', true)])];

  it('keeps a last turn that ended on a failed tool', () => {
    expect(statuses(hydrate(failed))).toEqual(['failed']);
  });

  it('is not cut short by a queued message', () => {
    const state = hydrate(failed);
    const items = [...state.items, { kind: 'user' as const, key: 'q', text: 'later', delivery: 'queued' as const }];
    expect(projectTurns(items)[0]!.status).toBe('failed');
  });

  it('keeps an error notice after the user writes again, through a resync', () => {
    let state = hydrate(failed);
    state = applyEvent(state, { type: 'error_occurred', session_id: 's1', message: 'provider down' } as SystemEvent, 1);
    state = sessionReducer(state, { type: 'local_send', messageId: 'u2', text: 'again', now: 2 });
    expect(statuses(state)[0]).toBe('failed');
    state = sessionReducer(state, {
      type: 'hydrate',
      messages: [...failed, record('u2', 'user', 'again')],
      session: null,
      now: 3,
    });
    expect(statuses(state)[0]).toBe('failed');
  });
});

describe('a history page starting mid-turn', () => {
  it('labels the partial turn like the full one', () => {
    for (const result of [SKIPPED, 'ENOENT']) {
      expect(statuses(hydrate(history(result, true).slice(1)))).toEqual(['completed', 'completed']);
    }
  });

  it('keeps the label when the older half is prepended', () => {
    const all = history(SKIPPED, true);
    let state = hydrate(all.slice(1));
    state = sessionReducer(state, { type: 'prepend_history', messages: all.slice(0, 1), hasMore: false, now: 1 });
    expect(statuses(state)).toEqual(['completed', 'completed']);
  });
});
