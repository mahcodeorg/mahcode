// Parsers for patch text carried in tool arguments: unified diffs (`diff --git`,
// `---`/`+++`, `@@` hunks; one or many files) and the `*** Begin Patch` envelope.

import type { DiffLine, Hunk } from './diff';

export type FileStatus = 'modified' | 'added' | 'deleted' | 'renamed';

export interface PatchFile {
  oldPath: string | null;
  newPath: string | null;
  status: FileStatus;
  hunks: Hunk[];
  /** False when hunk headers carried no usable line numbers. */
  lineNumbers: boolean;
}

const HUNK_RE = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/;

export function parsePatch(text: string): PatchFile[] {
  const normalized = text.replace(/\r\n?/g, '\n');
  if (/^\*\*\* Begin Patch/m.test(normalized)) return parseEnvelope(normalized);
  return parseUnified(normalized);
}

function stripPrefix(path: string): string | null {
  const clean = (path.split('\t')[0] ?? '').trim();
  if (clean === '/dev/null') return null;
  return clean.replace(/^[ab]\//, '');
}

function newFile(): PatchFile {
  return { oldPath: null, newPath: null, status: 'modified', hunks: [], lineNumbers: true };
}

function finalize(file: PatchFile): PatchFile {
  if (file.oldPath === null && file.newPath !== null && file.status === 'modified') file.status = 'added';
  else if (file.newPath === null && file.oldPath !== null && file.status === 'modified') file.status = 'deleted';
  else if (file.oldPath && file.newPath && file.oldPath !== file.newPath && file.status === 'modified') file.status = 'renamed';
  return file;
}

interface UnifiedState {
  files: PatchFile[];
  file: PatchFile | null;
  hunk: Hunk | null;
  oldNo: number;
  newNo: number;
  prevHunkEnd: number;
}

function startFile(st: UnifiedState): PatchFile {
  if (st.file && (st.file.hunks.length > 0 || st.file.oldPath || st.file.newPath)) st.files.push(finalize(st.file));
  st.file = newFile();
  st.hunk = null;
  st.prevHunkEnd = 0;
  return st.file;
}

function ensureHunk(st: UnifiedState, file: PatchFile): Hunk {
  if (st.hunk) return st.hunk;
  // Bare +/- lines without an @@ header: numbers are unknown.
  file.lineNumbers = false;
  st.hunk = { oldStart: 1, oldLines: 0, newStart: 1, newLines: 0, lines: [], skippedBefore: null };
  file.hunks.push(st.hunk);
  return st.hunk;
}

function openHunk(st: UnifiedState, file: PatchFile, header: RegExpExecArray) {
  st.oldNo = Number(header[1]);
  st.newNo = Number(header[3]);
  const oldLines = header[2] === undefined ? 1 : Number(header[2]);
  const hunk: Hunk = {
    oldStart: st.oldNo,
    oldLines,
    newStart: st.newNo,
    newLines: header[4] === undefined ? 1 : Number(header[4]),
    lines: [],
    // A zero-length old range names the line *after which* the insertion lands.
    skippedBefore: Math.max(0, st.oldNo - (oldLines === 0 ? 0 : 1) - st.prevHunkEnd),
  };
  st.prevHunkEnd = st.oldNo - 1 + oldLines + (oldLines === 0 ? 1 : 0);
  st.hunk = hunk;
  file.hunks.push(hunk);
}

function parseUnified(text: string): PatchFile[] {
  const st: UnifiedState = { files: [], file: null, hunk: null, oldNo: 1, newNo: 1, prevHunkEnd: 0 };
  const lines = text.split('\n');
  if (lines.length > 0 && lines[lines.length - 1] === '') lines.pop();

  for (const raw of lines) {
    if (raw.startsWith('diff --git ')) {
      const file = startFile(st);
      const m = /^diff --git a\/(.+) b\/(.+)$/.exec(raw);
      if (m) Object.assign(file, { oldPath: m[1], newPath: m[2] });
      continue;
    }
    let file = st.file ?? startFile(st);
    const betweenHunks = !st.hunk || hunkComplete(st.hunk);
    if (raw.startsWith('--- ') && betweenHunks) {
      if (file.hunks.length > 0) file = startFile(st);
      file.oldPath = stripPrefix(raw.slice(4));
      continue;
    }
    if (raw.startsWith('+++ ') && betweenHunks) {
      file.newPath = stripPrefix(raw.slice(4));
      continue;
    }
    if (betweenHunks && /^(index |new file mode|deleted file mode|old mode|new mode|similarity index|Binary files)/.test(raw)) {
      if (raw.startsWith('new file mode')) file.status = 'added';
      if (raw.startsWith('deleted file mode')) file.status = 'deleted';
      continue;
    }
    if (betweenHunks && raw.startsWith('rename from ')) {
      file.oldPath = raw.slice(12);
      file.status = 'renamed';
      continue;
    }
    if (betweenHunks && raw.startsWith('rename to ')) {
      file.newPath = raw.slice(10);
      continue;
    }
    const header = HUNK_RE.exec(raw);
    if (header) {
      openHunk(st, file, header);
      continue;
    }
    if (raw.startsWith('@@')) {
      // Header without numbers (e.g. "@@" or "@@ fn name @@").
      file.lineNumbers = false;
      st.hunk = { oldStart: st.oldNo, oldLines: 0, newStart: st.newNo, newLines: 0, lines: [], skippedBefore: null };
      file.hunks.push(st.hunk);
      continue;
    }
    if (raw.startsWith('\\')) continue; // "\ No newline at end of file"
    pushLine(ensureHunk(st, file), raw, () => [st.oldNo, st.newNo], (o, n) => {
      st.oldNo = o;
      st.newNo = n;
    });
  }
  if (st.file) st.files.push(finalize(st.file));
  for (const f of st.files) for (const h of f.hunks) fixCounts(h, f.lineNumbers);
  return st.files.filter((f) => f.hunks.length > 0 || f.oldPath || f.newPath);
}

/** A hunk is complete once its declared old/new line counts are consumed. */
function hunkComplete(hunk: Hunk): boolean {
  const old = hunk.lines.filter((l) => l.kind !== 'add').length;
  const neu = hunk.lines.filter((l) => l.kind !== 'del').length;
  return old >= hunk.oldLines && neu >= hunk.newLines;
}

function pushLine(hunk: Hunk, raw: string, get: () => [number, number], set: (o: number, n: number) => void) {
  const [oldNo, newNo] = get();
  const marker = raw[0];
  const text = raw.slice(1);
  let line: DiffLine;
  if (marker === '+') {
    line = { kind: 'add', text, oldNo: null, newNo };
    set(oldNo, newNo + 1);
  } else if (marker === '-') {
    line = { kind: 'del', text, oldNo, newNo: null };
    set(oldNo + 1, newNo);
  } else {
    // ' ' context, or a context line whose leading space was stripped.
    line = { kind: 'context', text: marker === ' ' ? text : raw, oldNo, newNo };
    set(oldNo + 1, newNo + 1);
  }
  hunk.lines.push(line);
}

function fixCounts(hunk: Hunk, numbered: boolean) {
  if (numbered) return;
  hunk.oldLines = hunk.lines.filter((l) => l.kind !== 'add').length;
  hunk.newLines = hunk.lines.filter((l) => l.kind !== 'del').length;
  for (const line of hunk.lines) {
    line.oldNo = null;
    line.newNo = null;
  }
}

/** `*** Begin Patch` / `*** Update File:` envelope (no line numbers). */
function parseEnvelope(text: string): PatchFile[] {
  const files: PatchFile[] = [];
  let file: PatchFile | null = null;
  let hunk: Hunk | null = null;
  const blankHunk = (): Hunk => ({ oldStart: 0, oldLines: 0, newStart: 0, newLines: 0, lines: [], skippedBefore: null });
  for (const raw of text.split('\n')) {
    const op = /^\*\*\* (Update|Add|Delete) File: (.+)$/.exec(raw);
    if (op) {
      const path = op[2]!.trim();
      const status: FileStatus = op[1] === 'Add' ? 'added' : op[1] === 'Delete' ? 'deleted' : 'modified';
      file = {
        oldPath: status === 'added' ? null : path,
        newPath: status === 'deleted' ? null : path,
        status,
        hunks: [],
        lineNumbers: false,
      };
      files.push(file);
      hunk = null;
      continue;
    }
    if (!file) continue;
    const move = /^\*\*\* Move to: (.+)$/.exec(raw);
    if (move) {
      file.newPath = move[1]!.trim();
      file.status = 'renamed';
      continue;
    }
    if (raw.startsWith('***')) continue; // End Patch / End of File
    if (raw.startsWith('@@')) {
      hunk = blankHunk();
      file.hunks.push(hunk);
      continue;
    }
    if (!hunk) {
      hunk = blankHunk();
      file.hunks.push(hunk);
    }
    pushLine(hunk, raw, () => [0, 0], () => undefined);
  }
  for (const f of files) {
    f.hunks = f.hunks.filter((h) => h.lines.length > 0);
    for (const h of f.hunks) fixCounts(h, false);
  }
  return files;
}
