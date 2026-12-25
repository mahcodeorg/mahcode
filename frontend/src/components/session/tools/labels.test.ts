import { describe, expect, it } from 'vitest';
import { quietLabel } from './labels';
import { selectRenderer, toolKind } from './registry';

const kind = (name: string, args: unknown) => toolKind(selectRenderer(name, args), name);

describe('toolKind', () => {
  it('keeps diff cards for edit/write/patch', () => {
    expect(kind('edit', { path: 'a.rs', old_string: 'a', new_string: 'b' })).toBe('diff');
    expect(kind('write', { path: 'a.rs', content: 'x' })).toBe('diff');
    expect(kind('patch', { patch: '@@ -1 +1 @@\n-a\n+b' })).toBe('diff');
  });

  it('renders low-value tools, shell and unknown tools as quiet rows', () => {
    for (const name of ['read', 'glob', 'grep', 'ls', 'agents', 'web_fetch', 'web_search', 'todo', 'skill', 'question', 'mystery']) {
      expect(kind(name, { path: 'x', pattern: '*' })).toBe('quiet');
    }
    expect(kind('shell', { command: 'ls' })).toBe('quiet');
    // An edit without diffable args is no longer a big card either.
    expect(kind('edit', { path: 'a' })).toBe('quiet');
  });

  it('routes subagent and spawn_agent to the subagent row', () => {
    expect(kind('subagent', { name: 'coder', prompt: 'x' })).toBe('subagent');
    expect(kind('spawn_agent', {})).toBe('subagent');
  });
});

describe('quietLabel', () => {
  it('uses past tense when done and present participle while running', () => {
    expect(quietLabel('read', { path: 'src/foo.rs' }, false)).toEqual({ verb: 'Read', subject: 'src/foo.rs', mono: true });
    expect(quietLabel('read', { path: 'src/foo.rs' }, true).verb).toBe('Reading');
  });

  it('shortens long read paths and keeps line ranges', () => {
    expect(quietLabel('read', { path: '/Users/me/work/proj/src/lib/x.ts', offset: 10, limit: 5 }, false).subject).toBe(
      '…/src/lib/x.ts · L10–14',
    );
  });

  it('labels searches, shell, web and todo calls', () => {
    expect(quietLabel('glob', { pattern: '**/agents/*' }, false)).toMatchObject({ verb: 'Searched', subject: '**/agents/*' });
    expect(quietLabel('grep', { pattern: 'TODO', path: 'src' }, false)).toMatchObject({ verb: 'Searched', subject: 'TODO in src' });
    expect(quietLabel('shell', { command: 'cargo test' }, false)).toMatchObject({ verb: 'Ran', subject: 'cargo test', mono: true });
    expect(quietLabel('agents', { pattern: 'equity-researcher' }, false)).toMatchObject({
      verb: 'Looked up agents',
      subject: 'equity-researcher',
      mono: false,
    });
    expect(quietLabel('web_search', { query: 'rust 2024' }, true)).toMatchObject({ verb: 'Searching web', subject: 'rust 2024' });
    expect(quietLabel('todo', { todos: [{}, {}] }, false)).toMatchObject({ verb: 'Updated todos', subject: '2 items' });
  });

  it('falls back to the raw tool name for unknown tools', () => {
    expect(quietLabel('mcp_thing', { url: 'https://x.dev' }, false)).toEqual({ verb: 'mcp_thing', subject: 'https://x.dev', mono: false });
  });

  it('labels session_migration with prose arrow subject', () => {
    expect(quietLabel('session_migration', { from: 'Claude Code', to: 'Codex' }, false)).toEqual({
      verb: 'Switched',
      subject: 'Claude Code → Codex',
      mono: false,
    });
    expect(quietLabel('session_migration', { from: 'Claude Code', to: 'Codex' }, true).verb).toBe('Switching');
    expect(quietLabel('session_migration', { from: 'A', to: 'B', note: 'earlier messages summarized' }, false).subject).toBe('A → B · earlier messages summarized');
  });
});
