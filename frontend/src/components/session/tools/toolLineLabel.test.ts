import { describe, expect, it } from 'vitest';
import type { ToolCard } from '../../../session/state';
import { runSentence, toolLineLabel } from './toolLineLabel';

function card(
  name: string,
  args: unknown = {},
  over: Partial<ToolCard> = {},
): ToolCard {
  return {
    callId: 'c1',
    name,
    args,
    output: 'ok',
    isError: false,
    completed: true,
    ...over,
  };
}

describe('toolLineLabel', () => {
  it('maps phase-aware verbs and icons for core native tools', () => {
    expect(toolLineLabel(card('read', { path: 'a/b/c/d.ts' }, { completed: false }))).toEqual({
      verb: 'Reading',
      target: '…/b/c/d.ts',
      icon: 'read',
      mono: true,
    });
    expect(toolLineLabel(card('read', { path: 'src/d.ts' }))).toEqual({
      verb: 'Read',
      target: 'src/d.ts',
      icon: 'read',
      mono: true,
    });
    expect(toolLineLabel(card('read', { path: 'src/d.ts' }, { isError: true }))).toEqual({
      verb: "Couldn't read",
      target: 'src/d.ts',
      icon: 'read',
      mono: true,
    });

    expect(toolLineLabel(card('edit', { path: 'src/tax.ts' }))).toMatchObject({
      verb: 'Edited',
      target: 'src/tax.ts',
      icon: 'edit',
      mono: true,
    });
    expect(toolLineLabel(card('write', { path: 'src/new.ts' }))).toMatchObject({
      verb: 'Wrote',
      target: 'src/new.ts',
      icon: 'edit',
      mono: true,
    });
    expect(toolLineLabel(card('shell', { command: 'cargo test\necho done' }))).toMatchObject({
      verb: 'Ran',
      target: 'cargo test',
      icon: 'shell',
      mono: true,
    });
    expect(toolLineLabel(card('grep', { pattern: 'foo', path: 'src/a/b/c.ts' }))).toMatchObject({
      verb: 'Searched',
      target: 'foo in …/a/b/c.ts',
      icon: 'search',
      mono: true,
    });
    expect(toolLineLabel(card('ls', { path: 'src' }))).toMatchObject({
      verb: 'Listed',
      target: 'src',
      icon: 'list',
      mono: true,
    });
    expect(toolLineLabel(card('web_fetch', { url: 'https://docs.rs/tokio/latest/tokio/' }))).toMatchObject({
      verb: 'Fetched',
      target: 'docs.rs/tokio/latest/tokio/',
      icon: 'web',
      mono: true,
    });
    expect(toolLineLabel(card('todo', { todos: [{ content: 'a' }, { content: 'b' }] }))).toMatchObject({
      verb: 'Updated the plan',
      target: '2 items',
      icon: 'todo',
      mono: false,
    });
  });

  it('maps external-engine aliases (Claude Code, Codex, Antigravity) and MCP/subagent/unknown tools', () => {
    expect(toolLineLabel(card('Read', { file_path: 'src/app.tsx' }))).toMatchObject({
      verb: 'Read',
      target: 'src/app.tsx',
      icon: 'read',
    });
    expect(toolLineLabel(card('Bash', { command: 'npm test' }, { completed: false }))).toMatchObject({
      verb: 'Running',
      target: 'npm test',
      icon: 'shell',
    });
    expect(toolLineLabel(card('TodoWrite', { todos: [{ content: 'x' }] }, { completed: false }))).toMatchObject({
      verb: 'Updating the plan',
      target: '1 item',
      icon: 'todo',
    });
    expect(toolLineLabel(card('apply_patch', { changes: [{ path: 'a/b/c/d.rs' }] }))).toMatchObject({
      verb: 'Edited',
      target: '…/b/c/d.rs',
      icon: 'edit',
    });
    expect(toolLineLabel(card('mcp__github__get_issue', { number: 42 }))).toMatchObject({
      verb: 'Ran',
      target: 'github/get_issue',
      icon: 'mcp',
      mono: true,
    });
    expect(toolLineLabel(card('subagent', { Role: 'Codebase Researcher' }))).toMatchObject({
      verb: 'Ran agent',
      target: 'Codebase Researcher',
      icon: 'subagent',
    });
    expect(toolLineLabel(card('custom_widget', { query: 'alpha' }))).toMatchObject({
      verb: 'custom_widget',
      target: 'alpha',
      icon: 'other',
    });
  });

  it('truncates long first-line commands and URLs', () => {
    const longCmd = `${'x'.repeat(100)}\nsecond line`;
    const res = toolLineLabel(card('shell', { command: longCmd }));
    expect(res.target.length).toBe(80);
    expect(res.target.endsWith('…')).toBe(true);
    expect(res.target).not.toContain('second line');
  });
});

describe('runSentence', () => {
  it('summarizes completed tool runs in order of appearance', () => {
    expect(
      runSentence([
        card('read', { path: 'a.ts' }),
        card('Read', { file_path: 'b.ts' }),
        card('edit', { path: 'c.ts' }),
      ]),
    ).toBe('Read 2 files, edited 1 file');
  });

  it('produces a live variant for incomplete cards', () => {
    expect(
      runSentence([
        card('read', { path: 'a.ts' }, { completed: true }),
        card('read', { path: 'b.ts' }, { completed: false }),
      ]),
    ).toBe('Reading 1 file…');
  });

  it('returns empty string for empty input', () => {
    expect(runSentence([])).toBe('');
  });
});
