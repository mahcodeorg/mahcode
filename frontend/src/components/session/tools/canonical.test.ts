import { describe, expect, it } from 'vitest';
import { canonicalTool } from './canonical';
import { quietLabel } from './labels';
import { selectRenderer, toolSummary } from './registry';

describe('canonicalTool', () => {
  it('passes native and unknown tools through unchanged', () => {
    const args = { path: 'a', old_string: 'x', new_string: 'y' };
    expect(canonicalTool('edit', args)).toEqual({ name: 'edit', args });
    expect(canonicalTool('mystery', { a: 1 })).toEqual({ name: 'mystery', args: { a: 1 } });
  });

  it('is idempotent', () => {
    const once = canonicalTool('edit_file', { Path: 'a.rs', Target: 'x', Replacement: 'y' });
    expect(canonicalTool(once.name, once.args)).toEqual(once);
  });

  it('maps Antigravity line ranges to offset/limit', () => {
    expect(canonicalTool('view_file', { AbsolutePath: '/a.rs', StartLine: 10, EndLine: 19 })).toEqual({
      name: 'read',
      args: { path: '/a.rs', offset: 10, limit: 10 },
    });
  });

  it('accepts JSON-string arguments', () => {
    const tool = canonicalTool('write_file', JSON.stringify({ Path: 'a.txt', Content: 'hi' }));
    expect(tool).toEqual({ name: 'write', args: { path: 'a.txt', content: 'hi' } });
  });
});

describe('Claude Code tool cards', () => {
  it('renders Edit / MultiEdit / Write / NotebookEdit as diffs', () => {
    const edit = selectRenderer('Edit', { file_path: '/r/a.rs', old_string: 'a\nb', new_string: 'a\nc', replace_all: true });
    expect(edit.kind).toBe('diff');
    if (edit.kind === 'diff') {
      expect(edit.diff.verb).toBe('Edit');
      expect(edit.diff.files[0]!.path).toBe('/r/a.rs');
      expect(edit.diff.stats).toEqual({ added: 1, removed: 1 });
      expect(edit.diff.replaceAll).toBe(true);
    }
    const multi = selectRenderer('MultiEdit', { file_path: 'a', edits: [{ old_string: 'a', new_string: 'b' }] });
    expect(multi.kind).toBe('diff');
    const write = selectRenderer('Write', { file_path: '/r/new.rs', content: 'x\ny\n' });
    expect(write.kind === 'diff' && write.diff.verb).toBe('Write');
    expect(write.kind === 'diff' && write.diff.files[0]!.status).toBe('added');
    const nb = selectRenderer('NotebookEdit', { notebook_path: 'n.ipynb', cell_id: 'c1', new_source: 'print(1)' });
    expect(nb.kind === 'diff' && nb.diff.files[0]!.path).toBe('n.ipynb');
  });

  it('gives Bash the shell renderer and native labels', () => {
    expect(selectRenderer('Bash', { command: 'cargo test' })).toEqual({ kind: 'shell', command: 'cargo test' });
    expect(quietLabel('Bash', { command: 'ls' }, false)).toMatchObject({ verb: 'Ran', subject: 'ls' });
    expect(quietLabel('Read', { file_path: 'src/a.rs' }, false)).toMatchObject({ verb: 'Read', subject: 'src/a.rs' });
    expect(quietLabel('Grep', { pattern: 'foo', path: 'src', glob: '*.rs' }, true).verb).toBe('Searching');
    expect(toolSummary('Grep', { pattern: 'foo', path: 'src', glob: '*.rs' })).toBe('foo in src (*.rs)');
  });
});

describe('Antigravity tool cards', () => {
  it('renders edit_file and replace_file_content as edit diffs', () => {
    const a = selectRenderer('edit_file', { Path: '/r/STATE.md', Target: 'old line', Replacement: 'new line' });
    expect(a.kind === 'diff' && a.diff.files[0]!.path).toBe('/r/STATE.md');
    expect(a.kind === 'diff' && a.diff.stats).toEqual({ added: 1, removed: 1 });
    const b = selectRenderer('replace_file_content', {
      TargetFile: '/r/a.ts',
      TargetContent: 'x',
      ReplacementContent: 'y\nz',
      AllowMultiple: true,
      StartLine: 1,
      EndLine: 5,
      Description: 'd',
    });
    expect(b.kind === 'diff' && b.diff.verb).toBe('Edit');
    expect(b.kind === 'diff' && b.diff.replaceAll).toBe(true);
    expect(b.kind === 'diff' && b.diff.stats).toEqual({ added: 2, removed: 1 });
  });

  it('renders edit_file multi-hunk Edits as a multi-hunk edit diff', () => {
    const r = selectRenderer('edit_file', {
      Path: '/r/components/sidebar/WorkspaceSidebar.tsx',
      Edits: [
        { Target: '  oldProp?: boolean;', Replacement: '  newProp?: boolean;\n  extraProp?: string;' },
        { Target: 'return null;', Replacement: 'return <span />;' },
      ],
    });
    expect(r.kind).toBe('diff');
    if (r.kind === 'diff') {
      expect(r.diff.verb).toBe('Edit');
      expect(r.diff.files[0]!.path).toBe('/r/components/sidebar/WorkspaceSidebar.tsx');
      expect(r.diff.files[0]!.hunks.length).toBe(2);
      expect(r.diff.stats).toEqual({ added: 3, removed: 2 });
    }
    const jsonEncoded = selectRenderer('edit_file', {
      Path: '/r/components/session/SessionPane.tsx',
      Edits: JSON.stringify([{ Target: 'a', Replacement: 'b\nc' }]),
    });
    expect(jsonEncoded.kind === 'diff' && jsonEncoded.diff.stats).toEqual({ added: 2, removed: 1 });
  });

  it('renders multi_replace_file_content chunks as one multi-hunk edit', () => {
    const r = selectRenderer('multi_replace_file_content', {
      TargetFile: '/r/a.ts',
      ReplacementChunks: [
        { TargetContent: 'a', ReplacementContent: 'b' },
        { TargetContent: 'c', ReplacementContent: 'd' },
      ],
    });
    expect(r.kind === 'diff' && r.diff.files[0]!.hunks.length).toBe(2);
  });

  it('renders write_to_file and write_file as created files', () => {
    const a = selectRenderer('write_to_file', { TargetFile: '/r/new.md', CodeContent: '# hi\n', Overwrite: false });
    expect(a.kind === 'diff' && a.diff.verb).toBe('Write');
    expect(a.kind === 'diff' && a.diff.files[0]!.path).toBe('/r/new.md');
    const b = selectRenderer('write_file', { Path: '/r/b.txt', Content: 'one\ntwo' });
    expect(b.kind === 'diff' && b.diff.stats.added).toBe(2);
  });

  it('maps run_command / view_file / grep_search / find_by_name / list_dir to native rows', () => {
    expect(selectRenderer('run_command', { CommandLine: 'ls -la', WaitMsBeforeAsync: 5000 })).toEqual({
      kind: 'shell',
      command: 'ls -la',
    });
    expect(quietLabel('run_command', { CommandLine: 'ls' }, false)).toMatchObject({ verb: 'Ran', subject: 'ls' });
    expect(toolSummary('view_file', { AbsolutePath: 'src/a.rs', StartLine: 1, EndLine: 40 })).toBe('src/a.rs · L1–40');
    expect(quietLabel('read_file', { Path: 'src/a.rs' }, false)).toMatchObject({ verb: 'Read', subject: 'src/a.rs' });
    expect(toolSummary('grep_search', { Query: 'foo', SearchPath: 'src' })).toBe('foo in src');
    expect(toolSummary('find_by_name', { Pattern: '*.rs', SearchDirectory: 'crates' })).toBe('*.rs in crates');
    expect(quietLabel('list_dir', { DirectoryPath: '/r/src' }, false)).toMatchObject({ verb: 'Listed', subject: '/r/src' });
  });
});
