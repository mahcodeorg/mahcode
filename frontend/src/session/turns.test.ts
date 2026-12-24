import { describe, expect, it } from 'vitest';
import type { MessageRecord, SessionRecord } from '../api/types';
import { hydrateSession } from './hydrate';
import { initialSessionState, type AssistantItem, type TranscriptItem, type UserItem } from './state';
import { formatDuration, projectTurns, turnExpandKey } from './turns';

function user(key: string, text = 'hello', delivery?: UserItem['delivery']): UserItem {
  return delivery ? { kind: 'user', key, text, delivery } : { kind: 'user', key, text };
}

function assistant(
  key: string,
  over: Partial<Omit<AssistantItem, 'kind' | 'key'>> = {},
): AssistantItem {
  return {
    kind: 'assistant',
    key,
    messageId: key,
    content: '',
    thinking: null,
    thinkingDone: true,
    tools: [],
    streaming: false,
    startedAt: null,
    durationMs: null,
    ...over,
  };
}

describe('formatDuration', () => {
  it('formats seconds, minutes+seconds, and hours+minutes+seconds without zero padding', () => {
    expect(formatDuration(0)).toBe('0s');
    expect(formatDuration(4_000)).toBe('4s');
    expect(formatDuration(4_999)).toBe('4s');
    expect(formatDuration(72_000)).toBe('1m 12s');
    expect(formatDuration(3_785_000)).toBe('1h 3m 5s');
    expect(formatDuration(-1000)).toBe('0s');
    expect(formatDuration(Number.NaN)).toBe('0s');
  });
});

describe('projectTurns', () => {
  it('returns an empty list for an empty transcript', () => {
    expect(projectTurns([])).toEqual([]);
  });

  it('groups user messages with their following items and extracts final assistant text', () => {
    const items: TranscriptItem[] = [
      user('u1', 'Fix bug'),
      assistant('a1', {
        thinking: 'Checking files',
        tools: [
          { callId: 't1', name: 'read', args: { path: 'a.ts' }, output: 'ok', isError: false, completed: true },
        ],
        startedAt: 1000,
        durationMs: 2000,
      }),
      assistant('a2', {
        content: 'Fixed the bug in a.ts.',
        startedAt: 3000,
        durationMs: 2000,
      }),
      user('u2', 'Thanks'),
      assistant('a3', {
        content: 'You are welcome!',
        startedAt: 10_000,
        durationMs: 1000,
      }),
    ];

    const turns = projectTurns(items);
    expect(turns).toHaveLength(2);

    expect(turns[0]).toMatchObject({
      id: 'u1',
      status: 'completed',
      startedAt: 1000,
      endedAt: 5000,
      durationMs: 4000,
    });
    expect(turns[0]!.userItem?.key).toBe('u1');
    expect(turns[0]!.items.map((i) => i.key)).toEqual(['a1']);
    expect(turns[0]!.finalAssistantItem?.key).toBe('a2');

    expect(turns[1]).toMatchObject({
      id: 'u2',
      status: 'completed',
      startedAt: 10_000,
      endedAt: 11_000,
      durationMs: 1000,
    });
    expect(turns[1]!.items).toEqual([]);
    expect(turns[1]!.finalAssistantItem?.key).toBe('a3');
  });

  it('handles transcripts starting without a user message', () => {
    const items: TranscriptItem[] = [
      { kind: 'notice', key: 'n1', tone: 'compaction', label: 'Compaction', text: 'Summary' },
      assistant('a1', { content: 'Continuing from checkpoint.' }),
    ];

    const turns = projectTurns(items);
    expect(turns).toHaveLength(1);
    expect(turns[0]!.id).toBe('n1');
    expect(turns[0]!.userItem).toBeNull();
    expect(turns[0]!.items.map((i) => i.key)).toEqual(['n1']);
    expect(turns[0]!.finalAssistantItem?.content).toBe('Continuing from checkpoint.');
    expect(turns[0]!.status).toBe('completed');
  });

  it('splits thinking/tools into folded items when the final assistant item also carries text', () => {
    const items: TranscriptItem[] = [
      user('u1', 'Inspect'),
      assistant('a1', {
        thinking: 'Let me think',
        tools: [{ callId: 'c1', name: 'read', args: {}, output: 'ok', isError: false, completed: true }],
        content: 'All clear.',
      }),
    ];

    const turns = projectTurns(items);
    expect(turns).toHaveLength(1);
    expect(turns[0]!.items).toHaveLength(1);
    const folded = turns[0]!.items[0] as AssistantItem;
    expect(folded.content).toBe('');
    expect(folded.thinking).toBe('Let me think');
    expect(folded.tools).toHaveLength(1);

    expect(turns[0]!.finalAssistantItem).toMatchObject({
      key: 'a1',
      content: 'All clear.',
      thinking: null,
      tools: [],
    });
  });

  it('marks the running last turn and computes live duration from turnStartedAt', () => {
    const items: TranscriptItem[] = [
      user('u1', 'Done turn'),
      assistant('a1', { content: 'Done.', startedAt: 1000, durationMs: 3000 }),
      user('u2', 'Running turn'),
      assistant('a2', {
        streaming: true,
        startedAt: 22_000,
        tools: [{ callId: 'c1', name: 'Bash', args: {}, output: null, isError: false, completed: false, startedAt: 23_000 }],
      }),
    ];

    const turns = projectTurns(items, { running: true, turnStartedAt: 20_000, now: 36_000 });
    expect(turns).toHaveLength(2);
    expect(turns[0]!.status).toBe('completed');
    expect(turns[1]!.status).toBe('running');
    expect(turns[1]!.startedAt).toBe(20_000);
    expect(turns[1]!.endedAt).toBeNull();
    expect(turns[1]!.durationMs).toBe(16_000);
  });

  it('does not treat a trailing queued user message as running', () => {
    const items: TranscriptItem[] = [
      user('u1', 'Active'),
      assistant('a1', { streaming: true, startedAt: 10_000 }),
      user('u2', 'Queued follow-up', 'queued'),
    ];

    const turns = projectTurns(items, { running: true, turnStartedAt: 10_000, now: 15_000 });
    expect(turns).toHaveLength(2);
    expect(turns[0]!.status).toBe('running');
    expect(turns[1]!.status).toBe('completed');
  });

  it('detects interrupted turns from interrupted tool calls', () => {
    const items: TranscriptItem[] = [
      user('u1', 'Run long command'),
      assistant('a1', {
        startedAt: 1000,
        durationMs: 12_000,
        tools: [
          {
            callId: 'c1',
            name: 'Bash',
            args: { command: 'sleep 100' },
            output: null,
            isError: false,
            completed: true,
            interrupted: true,
          },
        ],
      }),
    ];

    const turns = projectTurns(items);
    expect(turns[0]!.status).toBe('interrupted');
    expect(turns[0]!.durationMs).toBe(12_000);
  });

  it('detects failed turns from error notices or unrecovered failed tools, but not recovered tool errors', () => {
    const failedNoticeTurn = projectTurns([
      user('u1', 'Fail'),
      assistant('a1', { startedAt: 1000, durationMs: 3000 }),
      { kind: 'notice', key: 'err1', tone: 'error', text: 'provider down' },
    ]);
    expect(failedNoticeTurn[0]!.status).toBe('failed');
    expect(failedNoticeTurn[0]!.durationMs).toBe(3000);

    const failedToolTurn = projectTurns([
      user('u2', 'Fail tool'),
      assistant('a2', {
        tools: [{ callId: 'c1', name: 'Bash', args: {}, output: 'exit 1', isError: true, completed: true }],
      }),
    ]);
    expect(failedToolTurn[0]!.status).toBe('failed');

    const recoveredTurn = projectTurns([
      user('u3', 'Recover'),
      assistant('a3', {
        tools: [{ callId: 'c1', name: 'read', args: {}, output: 'ENOENT', isError: true, completed: true }],
      }),
      assistant('a4', { content: 'Found it elsewhere.' }),
    ]);
    expect(recoveredTurn[0]!.status).toBe('completed');
    expect(recoveredTurn[0]!.finalAssistantItem?.content).toBe('Found it elsewhere.');
  });

  it('keeps subagent/attached items inside their turn', () => {
    const items: TranscriptItem[] = [
      user('u1', 'Delegate'),
      assistant('a1', {
        tools: [
          {
            callId: 'sub1',
            name: 'subagent',
            args: { Role: 'Researcher' },
            output: '{"child_session_id":"child-1"}',
            isError: false,
            completed: true,
            child: { sessionId: 'child-1', agent: 'Researcher', status: 'completed', summary: 'Found X' },
          },
        ],
      }),
      assistant('a2', { content: 'Summary from researcher: Found X.' }),
    ];

    const turns = projectTurns(items);
    expect(turns).toHaveLength(1);
    expect(turns[0]!.items).toHaveLength(1);
    expect((turns[0]!.items[0] as AssistantItem).tools[0]!.child?.sessionId).toBe('child-1');
    expect(turns[0]!.finalAssistantItem?.content).toBe('Summary from researcher: Found X.');
  });

  it('projects a history-hydrated transcript cleanly', () => {
    const messages: MessageRecord[] = [
      {
        id: 'm1',
        session_id: 's1',
        role: 'user',
        content: 'Check status',
        thinking: null,
        token_usage: null,
        created_at: '2026-01-01T00:00:00Z',
      },
      {
        id: 'm2',
        session_id: 's1',
        role: 'assistant',
        content: '',
        thinking: null,
        token_usage: null,
        tool_calls: [
          {
            id: 'tc1',
            session_id: 's1',
            message_id: 'm2',
            tool_name: 'read',
            arguments: { path: 'README.md' },
            result: '# mahcode',
            is_error: false,
            duration_ms: null,
            created_at: '2026-01-01T00:00:01Z',
          },
        ],
        created_at: '2026-01-01T00:00:02Z',
      },
      {
        id: 'm3',
        session_id: 's1',
        role: 'assistant',
        content: 'Everything looks good.',
        thinking: null,
        token_usage: null,
        created_at: '2026-01-01T00:00:04Z',
      },
    ];
    const session: SessionRecord = {
      id: 's1',
      project_id: 'p1',
      parent_session_id: null,
      agent: 'coder',
      title: 'Test',
      status: 'idle',
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-01T00:00:04Z',
      status_changed_at: '2026-01-01T00:00:04Z',
    };

    const hydrated = hydrateSession('s1', messages, session, initialSessionState('s1'), 10_000);
    const turns = projectTurns(hydrated.items, { running: hydrated.running, turnStartedAt: hydrated.turnStartedAt });

    expect(turns).toHaveLength(1);
    expect(turns[0]!.id).toBe('m1');
    expect(turns[0]!.userItem?.text).toBe('Check status');
    expect(turns[0]!.items.map((i) => i.key)).toEqual(['m2']);
    expect(turns[0]!.finalAssistantItem?.content).toBe('Everything looks good.');
    expect(turns[0]!.status).toBe('completed');
    expect(turns[0]!.durationMs).toBeNull();
  });

  it('keeps the last assistant reply unfolded when trailing notices follow it', () => {
    const items: TranscriptItem[] = [
      user('u1', 'Summarize status'),
      assistant('a1', {
        thinking: 'Checking logs',
        tools: [{ callId: 'c1', name: 'read', args: {}, output: 'ok', isError: false, completed: true }],
      }),
      assistant('a2', { content: 'All services are healthy.' }),
      { kind: 'notice', key: 'n1', tone: 'info', text: 'No older conversation history to compact yet.' },
      { kind: 'notice', key: 'n2', tone: 'compaction', label: 'Compaction', text: 'Checkpoint summary' },
    ];

    const turns = projectTurns(items);
    expect(turns).toHaveLength(1);
    expect(turns[0]!.items.map((i) => i.key)).toEqual(['a1']);
    expect(turns[0]!.finalAssistantItem?.key).toBe('a2');
    expect(turns[0]!.finalAssistantItem?.content).toBe('All services are healthy.');
    expect(turns[0]!.trailingItems.map((i) => i.key)).toEqual(['n1', 'n2']);
    expect(turns[0]!.status).toBe('completed');
  });

  it('splits thinking/tools while preserving trailing notices when the reply also carries them', () => {
    const items: TranscriptItem[] = [
      user('u1', 'Check'),
      assistant('a1', {
        thinking: 'Inspecting',
        tools: [{ callId: 'c1', name: 'read', args: {}, output: 'ok', isError: false, completed: true }],
        content: 'Looks good.',
      }),
      { kind: 'notice', key: 'n-err', tone: 'error', text: 'Later notice' },
    ];

    const turns = projectTurns(items);
    expect(turns).toHaveLength(1);
    expect(turns[0]!.items).toHaveLength(1);
    expect((turns[0]!.items[0] as AssistantItem).content).toBe('');
    expect(turns[0]!.finalAssistantItem?.content).toBe('Looks good.');
    expect(turns[0]!.trailingItems.map((i) => i.key)).toEqual(['n-err']);
    expect(turns[0]!.status).toBe('failed');
  });
});

describe('turnExpandKey', () => {
  it('stays stable for a headless leading turn when older steps and its user message are prepended', () => {
    const tool = { callId: 'c1', name: 'read', args: {}, output: 'ok', isError: false, completed: true };
    const initial = projectTurns([
      assistant('a2', { tools: [tool] }),
      assistant('a3', { content: 'Done.' }),
    ]);
    const withOlderSteps = projectTurns([
      assistant('a1', { tools: [tool] }),
      assistant('a2', { tools: [tool] }),
      assistant('a3', { content: 'Done.' }),
    ]);
    const withUserItem = projectTurns([
      user('u1', 'Do the task'),
      assistant('a1', { tools: [tool] }),
      assistant('a2', { tools: [tool] }),
      assistant('a3', { content: 'Done.' }),
    ]);

    expect(initial[0]!.id).toBe('a2');
    expect(withOlderSteps[0]!.id).toBe('a1');
    expect(withUserItem[0]!.id).toBe('u1');

    expect(turnExpandKey(initial[0]!)).toBe('a3');
    expect(turnExpandKey(withOlderSteps[0]!)).toBe('a3');
    expect(turnExpandKey(withUserItem[0]!)).toBe('a3');
  });

  it('falls back to the last folded item when there is no finalAssistantItem', () => {
    const tool = { callId: 'c1', name: 'read', args: {}, output: 'ok', isError: false, completed: true };
    const initial = projectTurns([assistant('a2', { tools: [tool] })]);
    const withOlderSteps = projectTurns([
      assistant('a1', { tools: [tool] }),
      assistant('a2', { tools: [tool] }),
    ]);
    expect(turnExpandKey(initial[0]!)).toBe('a2');
    expect(turnExpandKey(withOlderSteps[0]!)).toBe('a2');
  });
});
