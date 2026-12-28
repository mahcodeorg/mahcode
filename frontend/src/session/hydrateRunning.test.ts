import { describe, expect, it } from 'vitest';
import type { MessageRecord, SessionRecord } from '../api/types';
import { deriveActivity } from './activity';
import { hydrateSession } from './hydrate';
import { applyEvent } from './reducer';
import { initialSessionState, type AssistantItem } from './state';

const S = '22222222-2222-4222-8222-222222222222';
const M1 = '11111111-1111-4111-8111-111111111111';
const M2 = '33333333-3333-4333-8333-333333333333';

const session = (status: SessionRecord['status']): SessionRecord => ({
  id: S, project_id: 'p', parent_session_id: null, agent: 'claude_code', title: null, status, created_at: '', updated_at: '',
});

const message = (id: string, result: string | null): MessageRecord => ({
  id, session_id: S, role: 'assistant', content: '', thinking: null, token_usage: null, created_at: '2026-12-04T11:37:10Z',
  tool_calls: [{
    id: `call-${id}`, session_id: S, message_id: id, tool_name: 'Bash', arguments: { command: 'cargo test --workspace' },
    result, is_error: false, duration_ms: null, created_at: '2026-12-04T11:37:11Z',
  }],
});

const tools = (items: ReturnType<typeof hydrateSession>['items']) => items.filter((i): i is AssistantItem => i.kind === 'assistant').flatMap((i) => i.tools);

describe('hydrating an in-flight tool call', () => {
  it('keeps the unfinished call of a running session as a running card', () => {
    const state = hydrateSession(S, [message(M1, 'ok'), message(M2, null)], session('running'), initialSessionState(S), 0);
    const [done, live] = tools(state.items);
    expect(done).toMatchObject({ completed: true });
    expect(live).toMatchObject({ completed: false, name: 'Bash' });
    expect(live!.interrupted).toBeFalsy();
  });

  it('closes an abandoned call that is not the latest message', () => {
    const state = hydrateSession(S, [message(M1, null), message(M2, 'ok')], session('running'), initialSessionState(S), 0);
    expect(tools(state.items)[0]).toMatchObject({ completed: true, interrupted: true });
  });

  it('lets the activity line name the running command after a reload', () => {
    const state = hydrateSession(S, [message(M2, null)], session('running'), initialSessionState(S), Date.parse('2026-12-04T11:37:11Z') + 71_000);
    const activity = deriveActivity(state, true, Date.parse('2026-12-04T11:37:11Z') + 71_000);
    expect(activity).toMatchObject({ kind: 'tool', label: 'Running command' });
    expect(activity!.detail).toContain('cargo test');
  });

  // Native history names a call `<message>:<call>`; live events use `<call>`.
  it('closes the reloaded card when its live completion arrives', () => {
    const record = message(M2, null);
    record.tool_calls![0]!.id = `${M2}:call_1`;
    const reloaded = hydrateSession(S, [record], session('running'), initialSessionState(S), 0);
    const event = { kind: 'event', type: 'tool_completed', session_id: S, message_id: M2, call_id: 'call_1', is_error: true, output: "interrupted by the user's message" };
    const state = applyEvent(reloaded, event as never, 1);
    expect(tools(state.items)[0]).toMatchObject({ callId: 'call_1', completed: true, interrupted: true, isError: false });
  });
});
