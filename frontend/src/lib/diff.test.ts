import { describe, expect, it } from 'vitest';
import { diffLines, diffSequence, diffStats, pairChangedLines, splitLines, toHunks, trailingSkipped, wordDiff } from './diff';

const kinds = (text: string) => text.split('');
const sig = (lines: ReturnType<typeof diffLines>) => lines.map((l) => `${l.kind[0]}${l.text}`).join(' ');

describe('splitLines', () => {
  it('handles empty text, trailing newline, and CRLF', () => {
    expect(splitLines('')).toEqual([]);
    expect(splitLines('a\nb\n')).toEqual(['a', 'b']);
    expect(splitLines('a\r\nb')).toEqual(['a', 'b']);
    expect(splitLines('\n')).toEqual(['']);
  });
});

describe('diffSequence (Myers)', () => {
  it('produces a minimal edit script', () => {
    const ops = diffSequence(kinds('ABCABBA'), kinds('CBABAC'));
    const edits = ops.filter((o) => o.op !== '=').length;
    expect(edits).toBe(5); // classic Myers example: D = 5
  });

  it('orders deletions before insertions within a change run', () => {
    const ops = diffSequence(['a', 'x', 'b'], ['a', 'y', 'b']).map((o) => o.op);
    expect(ops).toEqual(['=', '-', '+', '=']);
  });

  it('handles empty sides', () => {
    expect(diffSequence([], ['a', 'b']).map((o) => o.op)).toEqual(['+', '+']);
    expect(diffSequence(['a'], []).map((o) => o.op)).toEqual(['-']);
    expect(diffSequence([], [])).toEqual([]);
  });
});

describe('diffLines', () => {
  it('detects pure insertions with line numbers', () => {
    const lines = diffLines('a\nb', 'a\nnew\nb');
    expect(sig(lines)).toBe('ca anew cb');
    expect(lines[1]).toMatchObject({ oldNo: null, newNo: 2 });
    expect(lines[2]).toMatchObject({ oldNo: 2, newNo: 3 });
  });

  it('detects deletions', () => {
    const lines = diffLines('a\nb\nc', 'a\nc');
    expect(sig(lines)).toBe('ca db cc');
    expect(lines[1]).toMatchObject({ oldNo: 2, newNo: null });
  });

  it('detects replacements and counts stats', () => {
    const lines = diffLines('import a\nimport c', 'import a\nimport b\nimport c2');
    expect(sig(lines)).toBe('cimport a dimport c aimport b aimport c2');
    expect(diffStats(lines)).toEqual({ added: 2, removed: 1 });
  });

  it('keeps unchanged middles as context across separate edits', () => {
    const lines = diffLines('1\n2\n3\n4\n5', '1\nX\n3\n4\nY');
    expect(sig(lines)).toBe('c1 d2 aX c3 c4 d5 aY');
  });
});

describe('toHunks', () => {
  const old = Array.from({ length: 20 }, (_, i) => `line${i + 1}`).join('\n');

  it('returns no hunks for identical text', () => {
    expect(toHunks(diffLines(old, old))).toEqual([]);
  });

  it('keeps three context lines and reports git hunk ranges', () => {
    const next = old.replace('line10', 'LINE10');
    const lines = diffLines(old, next);
    const hunks = toHunks(lines);
    expect(hunks).toHaveLength(1);
    const [h] = hunks;
    expect(h).toMatchObject({ oldStart: 7, oldLines: 7, newStart: 7, newLines: 7, skippedBefore: 6 });
    expect(h!.lines[0]!.text).toBe('line7');
    expect(h!.lines[h!.lines.length - 1]!.text).toBe('line13');
    expect(trailingSkipped(lines, hunks)).toBe(7);
  });

  it('splits distant changes and merges nearby ones', () => {
    const far = old.replace('line2', 'X').replace('line18', 'Y');
    const farHunks = toHunks(diffLines(old, far));
    expect(farHunks).toHaveLength(2);
    expect(farHunks[1]!.skippedBefore).toBe(15 - 6);

    const near = old.replace('line5', 'X').replace('line11', 'Y');
    expect(toHunks(diffLines(old, near))).toHaveLength(1);
  });

  it('clamps context at file boundaries and handles pure additions', () => {
    const hunks = toHunks(diffLines('', 'a\nb'));
    expect(hunks).toEqual([
      expect.objectContaining({ oldStart: 0, oldLines: 0, newStart: 1, newLines: 2, skippedBefore: 0 }),
    ]);
  });
});

describe('wordDiff', () => {
  it('marks only the changed word', () => {
    const wd = wordDiff('let value = 1;', 'let value = 2;');
    expect(wd).toEqual({ old: [[12, 13]], new: [[12, 13]] });
  });

  it('gives up on lines with nothing meaningful in common', () => {
    expect(wordDiff('alpha beta gamma', 'totally different text')).toBeNull();
  });
});

describe('pairChangedLines', () => {
  it('pairs i-th removed with i-th added line in a run', () => {
    const lines = diffLines('a\nb\nc', 'A\nB\nc');
    const pairs = pairChangedLines(lines);
    expect(pairs.get(lines[0]!)?.text).toBe('A');
    expect(pairs.get(lines[3]!)?.text).toBe('b');
    expect(pairs.has(lines[4]!)).toBe(false);
  });
});
