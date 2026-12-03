import { describe, expect, it } from 'vitest';
import type { McpServerStatus, SessionRecord } from '../api/types';
import {
  attachedSessionEntries,
  CARD_WIDTH,
  COLLAPSE_KEY,
  mcpListView,
  mcpRow,
  overviewMode,
  readCollapsed,
  sessionChanges,
  sessionFileChanges,
  subagentEntries,
  transcriptInset,
  writeCollapsed,
} from './overviewModel';
import type { AssistantItem, ToolCard, TranscriptItem } from './state';

const srv = (name: string, status: string, source = 'mahcode global'): McpServerStatus => ({ name, source, status });

const assistant = (key: string, tools: ToolCard[]): AssistantItem => ({
  kind: 'assistant',
  key,
  messageId: key,
  content: '',
  thinking: null,
  thinkingDone: true,
  tools,
  streaming: false,
  startedAt: null,
  durationMs: null,
});

const card = (callId: string, name: string, args: unknown, over: Partial<ToolCard> = {}): ToolCard => ({
  callId,
  name,
  args,
  output: 'ok',
  isError: false,
  completed: true,
  ...over,
});

describe('mcpRow status mapping', () => {
  it('parses connected servers with tool counts', () => {
    expect(mcpRow(srv('github', 'connected; discovered 12 tools'))).toMatchObject({ kind: 'connected', tools: 12, meta: '12 tools' });
    expect(mcpRow(srv('one', 'connected; discovered 1 tools'))).toMatchObject({ kind: 'connected', tools: 1, meta: '1 tool' });
    expect(mcpRow(srv('x', 'Connected'))).toMatchObject({ kind: 'connected', tools: null, meta: 'connected' });
  });

  it('maps failures, trust blocks and disabled states', () => {
    const failed = mcpRow(srv('linear', 'unavailable: spawn npx ENOENT'));
    expect(failed).toMatchObject({ kind: 'failed', meta: 'failed', detail: 'unavailable: spawn npx ENOENT' });
    expect(mcpRow(srv('cfg', 'invalid JSON configuration')).kind).toBe('failed');
    expect(mcpRow(srv('p', 'blocked until this project is trusted; run `mahcode mcp trust` from the project'))).toMatchObject({
      kind: 'blocked',
      meta: 'needs trust',
    });
    expect(mcpRow(srv('d', 'disabled'))).toMatchObject({ kind: 'disabled', meta: 'disabled' });
    expect(mcpRow(srv('n', 'not started'))).toMatchObject({ kind: 'idle', meta: 'not started' });
    expect(mcpRow(srv('s', 'shadowed by higher-precedence server'))).toMatchObject({ kind: 'disabled', meta: 'shadowed' });
    expect(mcpRow(srv('<discovery>', 'external MCP discovery is disabled in test builds')).kind).toBe('disabled');
  });
});

describe('mcpListView truncation and see-all', () => {
  const statuses = [
    srv('a', 'connected; discovered 3 tools'),
    srv('off', 'disabled'),
    srv('b', 'unavailable: timeout'),
    srv('c', 'connected; discovered 1 tools'),
    srv('d', 'blocked until this project is trusted'),
    srv('e', 'connected; discovered 9 tools'),
  ];

  it('shows at most four enabled servers in the compact list', () => {
    const view = mcpListView(statuses, false);
    expect(view.rows.map((r) => r.name)).toEqual(['a', 'b', 'c', 'd']);
    expect(view).toMatchObject({ total: 6, connected: 3, enabled: 5, hasMore: true });
  });

  it('expands to every server, disabled ones last', () => {
    const view = mcpListView(statuses, true);
    expect(view.rows.map((r) => r.name)).toEqual(['a', 'b', 'c', 'd', 'e', 'off']);
    expect(view.hasMore).toBe(true);
  });

  it('has nothing more to show when every server fits', () => {
    expect(mcpListView(statuses.slice(0, 3), false).hasMore).toBe(true);
    expect(mcpListView([statuses[0]!, statuses[2]!], false)).toMatchObject({ hasMore: false, total: 2 });
    expect(mcpListView([], false)).toMatchObject({ rows: [], total: 0, hasMore: false });
  });

  it('counts not-started servers as enabled but idle', () => {
    const view = mcpListView([srv('yab', 'not started'), srv('a', 'connected; discovered 3 tools')], false);
    expect(view).toMatchObject({ total: 2, enabled: 2, connected: 1, idle: 1 });
    expect(view.rows.map((r) => r.kind)).toEqual(['idle', 'connected']);
  });
});

describe('sessionChanges', () => {
  it('sums added/removed lines over successful edit, write and patch calls', () => {
    const items: TranscriptItem[] = [
      { kind: 'user', key: 'u', text: 'go' },
      assistant('m1', [
        card('e1', 'edit', { path: 'a.rs', old_string: 'one\ntwo', new_string: 'one\nTWO\nthree' }),
        card('r1', 'read', { path: 'a.rs' }),
      ]),
      assistant('m2', [
        card('w1', 'write', { path: 'b.rs', content: 'x\ny\nz\n' }),
        card('p1', 'apply_patch', { patch: '--- a/c.rs\n+++ b/c.rs\n@@ -1,2 +1,1 @@\n-gone\n keep\n' }),
      ]),
    ];
    expect(sessionChanges(items)).toEqual({ added: 2 + 3, removed: 1 + 1, edits: 3, lastCallId: 'p1' });
  });

  it('ignores failed and still-running edits', () => {
    const items = [
      assistant('m', [
        card('e1', 'edit', { path: 'a', old_string: 'a', new_string: 'b' }, { isError: true }),
        card('e2', 'write', { path: 'b', content: 'x' }, { completed: false }),
      ]),
    ];
    expect(sessionChanges(items)).toEqual({ added: 0, removed: 0, edits: 0, lastCallId: null });
  });
});

describe('sessionFileChanges', () => {
  it('aggregates per-file stats, lastCallId, and diff models across multiple edits', () => {
    const items: TranscriptItem[] = [
      assistant('m1', [
        card('e1', 'edit', { path: 'src/a.rs', old_string: 'one', new_string: 'one\ntwo' }),
        card('r1', 'read', { path: 'src/a.rs' }),
      ]),
      assistant('m2', [
        card('e2', 'edit', { path: 'src/a.rs', old_string: 'two', new_string: 'THREE' }),
        card('w1', 'write', { path: 'src/b.rs', content: 'x\ny\n' }),
        card('e3', 'edit', { path: 'src/b.rs', old_string: 'x', new_string: 'z' }, { isError: true }),
      ]),
    ];
    const files = sessionFileChanges(items);
    expect(files).toHaveLength(2);
    expect(files[0]).toMatchObject({ path: 'src/a.rs', added: 2, removed: 1, edits: 2, lastCallId: 'e2' });
    expect(files[0]!.diffs).toHaveLength(2);
    expect(files[1]).toMatchObject({ path: 'src/b.rs', added: 2, removed: 0, edits: 1, lastCallId: 'w1' });
    expect(files[1]!.diffs).toHaveLength(1);
  });
});

describe('subagentEntries', () => {
  it('lists subagent spawns with state and openable refs', () => {
    const items = [
      assistant('m', [
        card('s1', 'subagent', { name: 'reviewer', prompt: 'Review it' }, { completed: false }),
        card('s2', 'spawn_agent', { agent: 'coder', description: 'Fix bug' }, { child: { sessionId: 'c2', status: 'completed', agent: 'coder' } }),
        card('r', 'read', { path: 'x' }),
      ]),
    ];
    const entries = subagentEntries(items);
    expect(entries).toHaveLength(2);
    expect(entries[0]).toMatchObject({ agent: 'reviewer', task: 'Review it', state: 'running', ref: null });
    expect(entries[1]).toMatchObject({ agent: 'coder', task: 'Fix bug', state: 'completed', ref: { sessionId: 'c2' } });
  });
});

describe('layout', () => {
  it('floats only when the column fits the transcript beside the card', () => {
    expect(overviewMode(1152)).toBe('floating');
    expect(overviewMode(812)).toBe('popover');
    expect(overviewMode(768 + CARD_WIDTH + 48)).toBe('floating');
  });

  it('reserves a right inset matching the floating card width plus gutters', () => {
    expect(transcriptInset(1800, CARD_WIDTH)).toBe(CARD_WIDTH + 32);
    expect(transcriptInset(1152, CARD_WIDTH)).toBe(CARD_WIDTH + 32);
  });
});

describe('collapse persistence', () => {
  const memory = () => {
    const map = new Map<string, string>();
    return { getItem: (k: string) => map.get(k) ?? null, setItem: (k: string, v: string) => void map.set(k, v), map };
  };

  it('round-trips the collapsed flag', () => {
    const store = memory();
    expect(readCollapsed(store)).toBe(false);
    writeCollapsed(store, true);
    expect(store.map.get(COLLAPSE_KEY)).toBe('1');
    expect(readCollapsed(store)).toBe(true);
    writeCollapsed(store, false);
    expect(readCollapsed(store)).toBe(false);
  });

  it('tolerates missing or throwing storage', () => {
    const broken = {
      getItem: () => {
        throw new Error('blocked');
      },
      setItem: () => {
        throw new Error('blocked');
      },
    };
    expect(readCollapsed(null)).toBe(false);
    expect(readCollapsed(broken)).toBe(false);
    expect(() => writeCollapsed(broken, true)).not.toThrow();
  });
});

describe('skipped servers', () => {
  it('maps a self-reference skip to a grey disabled row, not failed', () => {
    const row = mcpRow({ name: 'local-mahcode', source: 'claude user', status: 'skipped: points at this mahcode daemon' });
    expect(row.kind).toBe('disabled');
    expect(row.meta).toBe('this daemon');
  });
});

describe('attachedSessionEntries', () => {
  const make = (id: string, over: Partial<SessionRecord> = {}): SessionRecord => ({
    id,
    project_id: 'p1',
    parent_session_id: null,
    owner_session_id: 'owner-1',
    agent: 'Code',
    title: `Task ${id}`,
    status: 'idle',
    created_at: '2026-01-01T00:00:00Z',
    updated_at: '2026-01-01T00:00:00Z',
    ...over,
  });

  it('filters by ownerId, excludes archived, and orders oldest first', () => {
    const sessions = [
      make('newer', { created_at: '2026-01-01T00:05:00Z', status: 'running', selected_model: 'antigravity/gemini-4-hydrogen-medium' }),
      make('older', { created_at: '2026-01-01T00:01:00Z', title: null, agent: 'Reviewer', status: 'faulted' }),
      make('done', { created_at: '2026-01-01T00:03:00Z', status: 'completed', selected_model: 'claude-code/claude-sonnet-4' }),
      make('archived', { archived_at: '2026-01-02T00:00:00Z' }),
      make('other-owner', { owner_session_id: 'owner-2' }),
      make('unattached', { owner_session_id: undefined }),
    ];

    expect(attachedSessionEntries(sessions, 'owner-1')).toEqual([
      { id: 'older', title: 'Reviewer', agent: 'Reviewer', state: 'failed', model: null, createdAt: '2026-01-01T00:01:00Z' },
      { id: 'done', title: 'Task done', agent: 'Code', state: 'completed', model: 'claude-sonnet-4', createdAt: '2026-01-01T00:03:00Z' },
      { id: 'newer', title: 'Task newer', agent: 'Code', state: 'running', model: 'gemini-4-hydrogen', createdAt: '2026-01-01T00:05:00Z' },
    ]);
  });
});
