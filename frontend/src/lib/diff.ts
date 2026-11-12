// Line and word diffing for tool-card diff views (Myers O(ND), git-like hunks).

export type DiffKind = 'context' | 'add' | 'del';

export interface DiffLine {
  kind: DiffKind;
  text: string;
  /** 1-based line number on the old side (null for additions). */
  oldNo: number | null;
  /** 1-based line number on the new side (null for deletions). */
  newNo: number | null;
}

export interface Hunk {
  oldStart: number;
  oldLines: number;
  newStart: number;
  newLines: number;
  lines: DiffLine[];
  /** Unchanged lines hidden between the previous hunk (or start) and this one; null when unknown. */
  skippedBefore: number | null;
}

export interface DiffStats {
  added: number;
  removed: number;
}

type Op = { op: '=' | '-' | '+'; a: number; b: number };

/** Above this edit distance the middle of the diff degrades to delete-all/insert-all. */
const MAX_EDIT_DISTANCE = 2000;

/** Splits text into lines; empty text has no lines and one trailing newline is ignored. */
export function splitLines(text: string): string[] {
  if (text === '') return [];
  const lines = text.replace(/\r\n?/g, '\n').split('\n');
  if (lines.length > 1 && lines[lines.length - 1] === '') lines.pop();
  return lines;
}

/** Myers shortest edit script between two sequences. Changes in each run are ordered deletions first. */
export function diffSequence<T>(a: readonly T[], b: readonly T[]): Op[] {
  let start = 0;
  while (start < a.length && start < b.length && a[start] === b[start]) start++;
  let endA = a.length;
  let endB = b.length;
  while (endA > start && endB > start && a[endA - 1] === b[endB - 1]) {
    endA--;
    endB--;
  }
  const ops: Op[] = [];
  for (let i = 0; i < start; i++) ops.push({ op: '=', a: i, b: i });
  const middle = myers(a.slice(start, endA), b.slice(start, endB));
  for (const m of middle) ops.push({ op: m.op, a: m.a + start, b: m.b + start });
  for (let i = 0; i < a.length - endA; i++) ops.push({ op: '=', a: endA + i, b: endB + i });
  return groupChanges(ops);
}

function myers<T>(a: readonly T[], b: readonly T[]): Op[] {
  const n = a.length;
  const m = b.length;
  if (n === 0 || m === 0) return replaceAll(n, m);
  const max = n + m;
  const offset = max + 1;
  let v = new Int32Array(2 * max + 2);
  const trace: Int32Array[] = [];
  let found = false;
  for (let d = 0; d <= max && !found; d++) {
    if (d > MAX_EDIT_DISTANCE) return replaceAll(n, m);
    trace.push(v);
    v = v.slice();
    for (let k = -d; k <= d; k += 2) {
      let x = k === -d || (k !== d && v[offset + k - 1]! < v[offset + k + 1]!) ? v[offset + k + 1]! : v[offset + k - 1]! + 1;
      let y = x - k;
      while (x < n && y < m && a[x] === b[y]) {
        x++;
        y++;
      }
      v[offset + k] = x;
      if (x >= n && y >= m) {
        found = true;
        break;
      }
    }
  }
  const ops: Op[] = [];
  let x = n;
  let y = m;
  for (let d = trace.length - 1; d >= 0; d--) {
    const tv = trace[d]!;
    const k = x - y;
    const prevK = k === -d || (k !== d && tv[offset + k - 1]! < tv[offset + k + 1]!) ? k + 1 : k - 1;
    const prevX = tv[offset + prevK]!;
    const prevY = prevX - prevK;
    while (x > prevX && y > prevY) {
      x--;
      y--;
      ops.push({ op: '=', a: x, b: y });
    }
    if (d > 0) {
      if (x === prevX) ops.push({ op: '+', a: x, b: prevY });
      else ops.push({ op: '-', a: prevX, b: y });
    }
    x = prevX;
    y = prevY;
  }
  return ops.reverse();
}

function replaceAll(n: number, m: number): Op[] {
  const ops: Op[] = [];
  for (let i = 0; i < n; i++) ops.push({ op: '-', a: i, b: 0 });
  for (let j = 0; j < m; j++) ops.push({ op: '+', a: n, b: j });
  return ops;
}

/** Reorders each contiguous change run so deletions precede insertions (git presentation). */
function groupChanges(ops: Op[]): Op[] {
  const out: Op[] = [];
  let dels: Op[] = [];
  let adds: Op[] = [];
  const flush = () => {
    out.push(...dels, ...adds);
    dels = [];
    adds = [];
  };
  for (const op of ops) {
    if (op.op === '=') {
      flush();
      out.push(op);
    } else if (op.op === '-') dels.push(op);
    else adds.push(op);
  }
  flush();
  return out;
}

/** Full line diff of two texts with 1-based line numbers starting at `oldStart`/`newStart`. */
export function diffLines(oldText: string, newText: string, oldStart = 1, newStart = 1): DiffLine[] {
  const a = splitLines(oldText);
  const b = splitLines(newText);
  return diffSequence(a, b).map((op) => {
    if (op.op === '=') return { kind: 'context', text: a[op.a]!, oldNo: op.a + oldStart, newNo: op.b + newStart };
    if (op.op === '-') return { kind: 'del', text: a[op.a]!, oldNo: op.a + oldStart, newNo: null };
    return { kind: 'add', text: b[op.b]!, oldNo: null, newNo: op.b + newStart };
  });
}

/** Groups a full diff into hunks with `context` unchanged lines around each change (git default 3). */
export function toHunks(lines: DiffLine[], context = 3): Hunk[] {
  const changed: number[] = [];
  lines.forEach((line, i) => line.kind !== 'context' && changed.push(i));
  if (changed.length === 0) return [];
  const ranges: Array<[number, number]> = [];
  for (const i of changed) {
    const from = Math.max(0, i - context);
    const to = Math.min(lines.length - 1, i + context);
    const last = ranges[ranges.length - 1];
    if (last && from <= last[1] + 1) last[1] = Math.max(last[1], to);
    else ranges.push([from, to]);
  }
  let prevEnd = -1;
  return ranges.map(([from, to]) => {
    const slice = lines.slice(from, to + 1);
    const hunk = makeHunk(slice, lines, from);
    hunk.skippedBefore = from - (prevEnd + 1);
    prevEnd = to;
    return hunk;
  });
}

function makeHunk(slice: DiffLine[], all: DiffLine[], from: number): Hunk {
  let oldBefore = 0;
  let newBefore = 0;
  for (let i = 0; i < from; i++) {
    if (all[i]!.kind !== 'add') oldBefore++;
    if (all[i]!.kind !== 'del') newBefore++;
  }
  const oldLines = slice.filter((l) => l.kind !== 'add').length;
  const newLines = slice.filter((l) => l.kind !== 'del').length;
  const firstOld = slice.find((l) => l.oldNo !== null)?.oldNo;
  const firstNew = slice.find((l) => l.newNo !== null)?.newNo;
  return {
    oldStart: oldLines > 0 && firstOld != null ? firstOld : oldBefore,
    oldLines,
    newStart: newLines > 0 && firstNew != null ? firstNew : newBefore,
    newLines,
    lines: slice,
    skippedBefore: null,
  };
}

/** Number of hidden unchanged lines after the last hunk. */
export function trailingSkipped(lines: DiffLine[], hunks: Hunk[]): number {
  if (hunks.length === 0) return 0;
  const last = hunks[hunks.length - 1]!.lines;
  const lastLine = last[last.length - 1]!;
  return lines.length - 1 - lines.lastIndexOf(lastLine);
}

export function diffStats(lines: Iterable<DiffLine>): DiffStats {
  let added = 0;
  let removed = 0;
  for (const line of lines) {
    if (line.kind === 'add') added++;
    else if (line.kind === 'del') removed++;
  }
  return { added, removed };
}

export type Range = [start: number, end: number];

const WORD_RE = /\w+|\s+|[^\w\s]/g;
const MAX_WORD_DIFF_CHARS = 1000;

/**
 * Character ranges that differ between two paired lines, by word tokens.
 * Returns null when the lines are too different (or too long) for highlights to help.
 */
export function wordDiff(oldLine: string, newLine: string): { old: Range[]; new: Range[] } | null {
  if (oldLine.length > MAX_WORD_DIFF_CHARS || newLine.length > MAX_WORD_DIFF_CHARS) return null;
  const a = oldLine.match(WORD_RE) ?? [];
  const b = newLine.match(WORD_RE) ?? [];
  const startsA = offsets(a);
  const startsB = offsets(b);
  const oldRanges: Range[] = [];
  const newRanges: Range[] = [];
  let common = 0;
  for (const op of diffSequence(a, b)) {
    if (op.op === '=') {
      if (a[op.a]!.trim()) common += a[op.a]!.length;
    } else if (op.op === '-') pushRange(oldRanges, startsA[op.a]!, startsA[op.a]! + a[op.a]!.length);
    else pushRange(newRanges, startsB[op.b]!, startsB[op.b]! + b[op.b]!.length);
  }
  const meaningful = Math.max(oldLine.trim().length, newLine.trim().length);
  if (meaningful === 0 || common / meaningful < 0.4) return null;
  return { old: oldRanges, new: newRanges };
}

function offsets(tokens: string[]): number[] {
  const out: number[] = [];
  let pos = 0;
  for (const t of tokens) {
    out.push(pos);
    pos += t.length;
  }
  return out;
}

function pushRange(ranges: Range[], start: number, end: number) {
  const last = ranges[ranges.length - 1];
  if (last && last[1] === start) last[1] = end;
  else ranges.push([start, end]);
}

/** Pairs deletions with additions inside each change run (i-th removed with i-th added). */
export function pairChangedLines(lines: DiffLine[]): Map<DiffLine, DiffLine> {
  const pairs = new Map<DiffLine, DiffLine>();
  let i = 0;
  while (i < lines.length) {
    if (lines[i]!.kind === 'context') {
      i++;
      continue;
    }
    const dels: DiffLine[] = [];
    const adds: DiffLine[] = [];
    while (i < lines.length && lines[i]!.kind === 'del') dels.push(lines[i++]!);
    while (i < lines.length && lines[i]!.kind === 'add') adds.push(lines[i++]!);
    for (let k = 0; k < Math.min(dels.length, adds.length); k++) {
      pairs.set(dels[k]!, adds[k]!);
      pairs.set(adds[k]!, dels[k]!);
    }
  }
  return pairs;
}
