import { describe, expect, it } from 'vitest';
import { buildRows, separatorLabel } from './diffRows';
import { shortPath, toolDiffFor } from './fileChanges';
import { selectRenderer, toolKind, toolSummary } from './registry';

describe('selectRenderer', () => {
  it('routes edit/write/patch (and aliases) to the diff renderer', () => {
    const edit = selectRenderer('edit', { path: 'a.go', old_string: 'x', new_string: 'y' });
    expect(edit.kind).toBe('diff');
    expect(selectRenderer('write', { path: 'a', content: 'hi' }).kind).toBe('diff');
    expect(selectRenderer('apply_patch', { patch: '@@ -1 +1 @@\n-a\n+b' }).kind).toBe('diff');
    expect(selectRenderer('multiedit', { path: 'a', edits: [{ old_string: 'a', new_string: 'b' }] }).kind).toBe('diff');
  });

  it('accepts JSON-string arguments', () => {
    expect(selectRenderer('edit', JSON.stringify({ path: 'a', old_string: 'a', new_string: 'b' })).kind).toBe('diff');
  });

  it('falls back to generic when diff args are missing or the tool is unknown', () => {
    expect(selectRenderer('edit', { path: 'a' }).kind).toBe('generic');
    expect(selectRenderer('patch', { path: 'a', patch: '' }).kind).toBe('generic');
    expect(selectRenderer('mystery', { anything: 1 }).kind).toBe('generic');
    expect(selectRenderer('edit', 'not json').kind).toBe('generic');
  });

  it('gives shell/bash a command renderer', () => {
    expect(selectRenderer('shell', { command: 'ls -la' })).toEqual({ kind: 'shell', command: 'ls -la' });
    expect(selectRenderer('bash', {}).kind).toBe('generic');
  });
});

describe('toolKind', () => {
  it('routes created sessions to a session row, not a quiet row', () => {
    expect(toolKind(selectRenderer('create_session', {}), 'create_session')).toBe('session');
    expect(toolKind(selectRenderer('mcp__local-mahcode__create_session', {}), 'mcp__local-mahcode__create_session')).toBe('session');
    expect(toolKind(selectRenderer('subagent', {}), 'subagent')).toBe('subagent');
    expect(toolKind(selectRenderer('read', { path: 'a' }), 'read')).toBe('quiet');
  });
});

describe('toolDiffFor', () => {
  it('edit: diffs old vs new without absolute line numbers', () => {
    const diff = toolDiffFor('edit', { path: 'x.ts', old_string: 'a\nb\nc', new_string: 'a\nB\nc', replace_all: true });
    expect(diff).toMatchObject({ verb: 'Edit', stats: { added: 1, removed: 1 }, replaceAll: true });
    expect(diff!.files[0]!.lineNumbers).toBe(false);
  });

  it('write: every line is an addition numbered from 1', () => {
    const diff = toolDiffFor('write', { path: 'new.rs', content: 'fn a() {}\nfn b() {}\n' });
    expect(diff).toMatchObject({ verb: 'Write', stats: { added: 2, removed: 0 } });
    const file = diff!.files[0]!;
    expect(file).toMatchObject({ status: 'added', lineNumbers: true });
    expect(file.hunks[0]!.lines.map((l) => l.newNo)).toEqual([1, 2]);
  });

  it('patch: uses the path argument for a single-file patch and totals multiple files', () => {
    const single = toolDiffFor('patch', { path: 'src/x.rs', patch: '@@ -1,1 +1,2 @@\n a\n+b\n' });
    expect(single!.files[0]!.path).toBe('src/x.rs');
    const multi = toolDiffFor('patch', {
      patch: '--- a/one\n+++ b/one\n@@ -1 +1 @@\n-a\n+b\n--- a/two\n+++ b/two\n@@ -1 +1,2 @@\n x\n+y\n',
    });
    expect(multi!.files.map((f) => f.path)).toEqual(['one', 'two']);
    expect(multi!.stats).toEqual({ added: 2, removed: 1 });
  });
});

describe('diff rows', () => {
  it('highlights by extension and marks changed words', () => {
    const diff = toolDiffFor('edit', { path: 'x.ts', old_string: 'const a = 1;', new_string: 'const a = 2;' });
    const rows = buildRows(diff!.files[0]!);
    const del = rows.find((r) => r.type === 'line' && r.kind === 'del');
    expect(del?.type).toBe('line');
    if (del?.type !== 'line') return;
    expect(del.segments.some((s) => s.cls?.includes('hljs-keyword'))).toBe(true);
    expect(del.segments.filter((s) => s.marked).map((s) => s.text)).toEqual(['1']);
  });

  it('labels hidden context between hunks', () => {
    const base = { oldStart: 1, oldLines: 1, newStart: 1, newLines: 1, lines: [] };
    expect(separatorLabel({ ...base, skippedBefore: 0 }, 0, false)).toBeNull();
    expect(separatorLabel({ ...base, skippedBefore: 4 }, 1, false)).toBe('⋯ 4 unchanged lines');
    expect(separatorLabel({ ...base, skippedBefore: null }, 1, false)).toBe('⋯');
    expect(separatorLabel({ ...base, oldStart: 9, skippedBefore: 8 }, 0, true)).toBe('@@ -9,1 +1,1 @@  ⋯ 8 unchanged lines');
  });
});

describe('summaries', () => {
  it('shows read ranges and search patterns', () => {
    expect(toolSummary('read', { path: 'a.rs', offset: 10, limit: 5 })).toBe('a.rs · L10–14');
    expect(toolSummary('grep', { pattern: 'TODO', path: 'src', include: '*.rs' })).toBe('TODO in src (*.rs)');
    expect(toolSummary('shell', { command: 'cargo test' })).toBe('cargo test');
    expect(
      toolSummary('call_mcp_tool', {
        ServerName: 'remote_okxbot',
        ToolName: 'okx_list_positions',
        Arguments: { symbol: 'BTC-USDT' },
      }),
    ).toBe('remote_okxbot/okx_list_positions · BTC-USDT');
    expect(
      toolSummary('schedule', {
        DurationSeconds: 300,
        Prompt: 'Check orb5-premarket-research automation',
      }),
    ).toBe('Check orb5-premarket-research automation');
  });

  it('shortens long paths to the last three segments', () => {
    expect(shortPath('a/b.ts')).toBe('a/b.ts');
    expect(shortPath('/Users/me/work/proj/src/lib/x.ts')).toBe('…/src/lib/x.ts');
  });
});
