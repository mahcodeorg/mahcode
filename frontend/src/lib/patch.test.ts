import { describe, expect, it } from 'vitest';
import { parsePatch } from './patch';

const MULTI = `diff --git a/src/a.ts b/src/a.ts
index 111..222 100644
--- a/src/a.ts
+++ b/src/a.ts
@@ -1,3 +1,3 @@
 one
-two
+TWO
 three
@@ -10,2 +10,3 @@ function f() {
 ten
+ten-and-a-half
 eleven
diff --git a/new.md b/new.md
new file mode 100644
--- /dev/null
+++ b/new.md
@@ -0,0 +1,2 @@
+# Title
+body
`;

describe('parsePatch (unified)', () => {
  it('parses multiple files, hunks, and line numbers', () => {
    const files = parsePatch(MULTI);
    expect(files).toHaveLength(2);
    const [a, b] = files;
    expect(a).toMatchObject({ oldPath: 'src/a.ts', newPath: 'src/a.ts', status: 'modified', lineNumbers: true });
    expect(a!.hunks).toHaveLength(2);
    expect(a!.hunks[0]!.lines.map((l) => [l.kind, l.oldNo, l.newNo])).toEqual([
      ['context', 1, 1],
      ['del', 2, null],
      ['add', null, 2],
      ['context', 3, 3],
    ]);
    expect(a!.hunks[0]!.skippedBefore).toBe(0);
    expect(a!.hunks[1]).toMatchObject({ oldStart: 10, skippedBefore: 6 });
    expect(a!.hunks[1]!.lines[1]).toMatchObject({ kind: 'add', newNo: 11 });
    expect(b).toMatchObject({ oldPath: null, newPath: 'new.md', status: 'added' });
    expect(b!.hunks[0]!.lines.every((l) => l.kind === 'add')).toBe(true);
  });

  it('treats a "--- " deletion inside an unfinished hunk as a removed line', () => {
    const files = parsePatch('--- a/x\n+++ b/x\n@@ -1,2 +1,1 @@\n--- old rule\n keep\n');
    expect(files).toHaveLength(1);
    expect(files[0]!.hunks[0]!.lines.map((l) => [l.kind, l.text])).toEqual([
      ['del', '-- old rule'],
      ['context', 'keep'],
    ]);
  });

  it('accepts bare +/- lines without headers (numbers unknown)', () => {
    const [file] = parsePatch('-old\n+new\n same');
    expect(file!.lineNumbers).toBe(false);
    expect(file!.hunks[0]!.lines.map((l) => l.kind)).toEqual(['del', 'add', 'context']);
    expect(file!.hunks[0]!.lines[0]!.oldNo).toBeNull();
  });

  it('skips "no newline" markers and keeps stripped blank context lines', () => {
    const [file] = parsePatch('@@ -1,3 +1,3 @@\n a\n\n-b\n\\ No newline at end of file\n+c\n');
    expect(file!.hunks[0]!.lines.map((l) => l.kind)).toEqual(['context', 'context', 'del', 'add']);
  });
});

describe('parsePatch (*** Begin Patch envelope)', () => {
  it('parses update, add, delete, and move operations', () => {
    const text = [
      '*** Begin Patch',
      '*** Update File: src/lib.rs',
      '@@ fn main',
      ' fn main() {',
      '-    old();',
      '+    new();',
      ' }',
      '*** Add File: docs/new.md',
      '+hello',
      '*** Delete File: gone.txt',
      '*** Update File: a.txt',
      '*** Move to: b.txt',
      '@@',
      '-x',
      '+y',
      '*** End Patch',
    ].join('\n');
    const files = parsePatch(text);
    expect(files.map((f) => [f.status, f.oldPath, f.newPath])).toEqual([
      ['modified', 'src/lib.rs', 'src/lib.rs'],
      ['added', null, 'docs/new.md'],
      ['deleted', 'gone.txt', null],
      ['renamed', 'a.txt', 'b.txt'],
    ]);
    expect(files[0]!.lineNumbers).toBe(false);
    expect(files[0]!.hunks[0]!.lines.map((l) => l.kind)).toEqual(['context', 'del', 'add', 'context']);
    expect(files[2]!.hunks).toEqual([]);
  });
});
