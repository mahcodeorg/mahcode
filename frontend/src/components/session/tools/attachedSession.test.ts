import { describe, expect, it } from 'vitest';
import type { SessionRecord } from '../../../api/types';
import type { ToolCard } from '../../../session/state';
import {
  attachedRowClick,
  attachedSessionInfo,
  attachedSessionRef,
  childStatusForSession,
  createSessionId,
  isCreateSessionTool,
  sessionRecordFromOutput,
} from './attachedSession';

const ID = '38b0644a-126d-4342-9ded-0431a7dfc026';

const record = (over: Partial<SessionRecord> = {}): SessionRecord => ({
  id: ID,
  project_id: 'p1',
  parent_session_id: null,
  owner_session_id: 'owner-1',
  agent: 'Code',
  title: 'Build API',
  status: 'running',
  selected_model: 'wirellm/main',
  created_at: '2026-01-01T00:00:00Z',
  updated_at: '2026-01-01T00:00:00Z',
  ...over,
});

const card = (over: Partial<ToolCard> = {}): ToolCard => ({
  callId: 'c1',
  name: 'create_session',
  args: { title: 'Build API', model: 'opencode-go/claude-haiku-5-5' },
  output: null,
  isError: false,
  completed: false,
  ...over,
});

const output = JSON.stringify({
  agent: 'Code',
  id: ID,
  owner_session_id: '11111111-1111-4111-8111-111111111111',
  title: 'Build API',
  selected_model: 'opencode-go/claude-haiku-5-5',
  status: 'idle',
});

describe('isCreateSessionTool', () => {
  it('matches the native name and its MCP-qualified forms', () => {
    expect(isCreateSessionTool('create_session')).toBe(true);
    expect(isCreateSessionTool('mcp__local-mahcode__create_session')).toBe(true);
    expect(isCreateSessionTool('mcp__remote-mahcode__create_session')).toBe(true);
    expect(isCreateSessionTool('local-mahcode/create_session')).toBe(true);
    expect(isCreateSessionTool('local-mahcode.create_session')).toBe(true);
  });

  it('rejects other tools and near misses', () => {
    expect(isCreateSessionTool('session_create')).toBe(false);
    expect(isCreateSessionTool('create_session_batch')).toBe(false);
    expect(isCreateSessionTool('mcp__server__create_session_ttl')).toBe(false);
    expect(isCreateSessionTool('create_sessions')).toBe(false);
    expect(isCreateSessionTool('subagent')).toBe(false);
    expect(isCreateSessionTool('')).toBe(false);
    expect(isCreateSessionTool('mcp__create_session')).toBe(false);
  });
});

describe('createSessionId', () => {
  it('reads the id from a plain JSON record', () => {
    expect(createSessionId(output)).toBe(ID);
    expect(createSessionId(JSON.stringify({ session_id: ID }))).toBe(ID);
  });

  it('reads a record wrapped in MCP content text', () => {
    const wrapped = JSON.stringify({ content: [{ type: 'text', text: output }] });
    expect(createSessionId(wrapped)).toBe(ID);
    expect(sessionRecordFromOutput(wrapped)).toMatchObject({ id: ID, title: 'Build API' });
  });

  it('reads a record embedded in surrounding prose', () => {
    expect(createSessionId(`Session created:\n${output}\nEnjoy.`)).toBe(ID);
  });

  it('prefers the id key over any other uuid in the payload', () => {
    const withOwner = JSON.stringify({ owner_session_id: '22222222-2222-4222-8222-222222222222', id: ID });
    expect(createSessionId(withOwner)).toBe(ID);
  });

  it('reads an id from doubly-encoded JSON text', () => {
    const escaped = `{"content":[{"type":"text","text":${JSON.stringify(output)}}]}`;
    expect(createSessionId(escaped)).toBe(ID);
  });

  it('returns null for missing or unparseable output', () => {
    expect(createSessionId(null)).toBeNull();
    expect(createSessionId('')).toBeNull();
    expect(createSessionId('failed to create session: not found')).toBeNull();
    expect(sessionRecordFromOutput('nope')).toBeNull();
  });
});

describe('attachedSessionInfo', () => {
  it('labels a completed call from its arguments and output', () => {
    const info = attachedSessionInfo(card({ completed: true, output }));
    expect(info).toMatchObject({
      id: ID,
      title: 'Build API',
      agent: 'Code',
      model: 'opencode-go/claude-haiku-5-5',
      state: 'completed',
    });
  });

  it('falls back through the record then a default title', () => {
    expect(attachedSessionInfo(card({ completed: true, args: {}, output })).title).toBe('Build API');
    const bare = JSON.stringify({ id: ID, status: 'idle' });
    expect(attachedSessionInfo(card({ completed: true, args: {}, output: bare })).title).toBe('Session');
  });

  it('prefers the live session record for status and model', () => {
    const info = attachedSessionInfo(card({ completed: true, output }), [
      record({ status: 'running', selected_model: 'wirellm/main' }),
    ]);
    expect(info.state).toBe('running');
    expect(info.model).toBe('opencode-go/claude-haiku-5-5');
    const withModelOnly = attachedSessionInfo(card({ completed: true, args: {}, output }), [
      record({ status: 'faulted', selected_model: 'wirellm/main' }),
    ]);
    expect(withModelOnly.state).toBe('failed');
    expect(withModelOnly.model).toBe('wirellm/main');
  });

  it('is running while the call is pending and failed when it errored', () => {
    expect(attachedSessionInfo(card()).state).toBe('running');
    expect(attachedSessionInfo(card({ completed: true, isError: true, output: 'boom' })).state).toBe('failed');
    expect(attachedSessionInfo(card({ completed: true, output: 'garbage' })).id).toBeNull();
  });
});

describe('attachedSessionRef', () => {
  it('is null until the session id is known', () => {
    expect(attachedSessionRef(card())).toBeNull();
    expect(attachedSessionRef(card({ completed: true, output }))).toEqual({
      sessionId: ID,
      agent: 'Build API',
      status: 'completed',
      kind: 'attached',
    });
  });
});

describe('childStatusForSession', () => {
  it('maps daemon statuses onto the row vocabulary', () => {
    expect(childStatusForSession('running')).toBe('running');
    expect(childStatusForSession('faulted')).toBe('failed');
    expect(childStatusForSession('idle')).toBe('completed');
    expect(childStatusForSession('completed')).toBe('completed');
    expect(childStatusForSession(undefined)).toBeUndefined();
  });
});

describe('attachedRowClick', () => {
  it('opens the session through the host when the id is known', () => {
    const opened: string[] = [];
    const host = { sessions: [], open: (ref: { sessionId: string }) => opened.push(ref.sessionId) };
    let toggled = false;
    attachedRowClick(host, { sessionId: ID, kind: 'attached' }, () => {
      toggled = true;
    });
    expect(opened).toEqual([ID]);
    expect(toggled).toBe(false);
  });

  it('expands the raw call when there is no host or no id yet', () => {
    let toggles = 0;
    attachedRowClick(null, { sessionId: ID }, () => {
      toggles += 1;
    });
    attachedRowClick({ sessions: [], open: () => undefined }, null, () => {
      toggles += 1;
    });
    expect(toggles).toBe(2);
  });
});
