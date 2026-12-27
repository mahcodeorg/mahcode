// Turns file-mutating tool arguments (edit / write / patch and common aliases)
// into renderable diffs. Mirrors the TUI tool card: edits diff old_string vs
// new_string, writes show every line as added, patches parse unified hunks.

import { pathSegments, pathSeparator } from '../../../lib/paths';
import { diffLines, diffStats, toHunks, trailingSkipped, type DiffLine, type DiffStats, type Hunk } from '../../../lib/diff';
import { parsePatch, type FileStatus } from '../../../lib/patch';

export type DiffVerb = 'Edit' | 'Write' | 'Patch';

export interface FileDiffModel {
  path: string;
  status: FileStatus;
  hunks: Hunk[];
  /** False when absolute line numbers are unknown (edit snippets, numberless patches). */
  lineNumbers: boolean;
  /** Unchanged lines hidden after the last hunk, when known. */
  skippedAfter: number;
  stats: DiffStats;
}

export interface ToolDiff {
  verb: DiffVerb;
  files: FileDiffModel[];
  stats: DiffStats;
  replaceAll: boolean;
}

type DiffKindId = 'edit' | 'multiedit' | 'write' | 'patch';

/** Tool name → diff renderer kind. Unknown names fall back to the generic card. */
export const DIFF_TOOLS: Record<string, DiffKindId> = {
  edit: 'edit',
  str_replace: 'edit',
  replace: 'edit',
  multiedit: 'multiedit',
  multi_edit: 'multiedit',
  write: 'write',
  create: 'write',
  create_file: 'write',
  write_file: 'write',
  patch: 'patch',
  apply_patch: 'patch',
};

export const EDIT_CONTEXT_LINES = 3;

export function parseArgs(args: unknown): Record<string, unknown> | null {
  let value = args;
  if (typeof value === 'string') {
    try {
      value = JSON.parse(value);
    } catch {
      return null;
    }
  }
  return value && typeof value === 'object' && !Array.isArray(value) ? (value as Record<string, unknown>) : null;
}

function str(record: Record<string, unknown>, ...keys: string[]): string | null {
  for (const key of keys) {
    const value = record[key];
    if (typeof value === 'string') return value;
  }
  return null;
}

export function argPath(record: Record<string, unknown>): string {
  return str(record, 'path', 'file_path', 'filePath', 'filename') ?? '';
}

function editHunks(oldText: string, newText: string): { hunks: Hunk[]; skippedAfter: number } {
  const lines = diffLines(oldText, newText);
  const hunks = toHunks(lines, EDIT_CONTEXT_LINES);
  return { hunks, skippedAfter: trailingSkipped(lines, hunks) };
}

function model(path: string, status: FileStatus, hunks: Hunk[], lineNumbers: boolean, skippedAfter = 0): FileDiffModel {
  return { path, status, hunks, lineNumbers, skippedAfter, stats: diffStats(hunks.flatMap((h) => h.lines)) };
}

function total(files: FileDiffModel[]): DiffStats {
  return files.reduce((acc, f) => ({ added: acc.added + f.stats.added, removed: acc.removed + f.stats.removed }), {
    added: 0,
    removed: 0,
  });
}

function editDiff(record: Record<string, unknown>): FileDiffModel[] | null {
  const oldText = str(record, 'old_string', 'oldString', 'old_str');
  const newText = str(record, 'new_string', 'newString', 'new_str');
  if (oldText === null && newText === null) return null;
  const { hunks, skippedAfter } = editHunks(oldText ?? '', newText ?? '');
  return [model(argPath(record), 'modified', hunks, false, skippedAfter)];
}

function multiEditDiff(record: Record<string, unknown>): FileDiffModel[] | null {
  const edits = record.edits;
  if (!Array.isArray(edits)) return editDiff(record);
  const hunks: Hunk[] = [];
  for (const edit of edits) {
    const e = parseArgs(edit);
    if (!e) continue;
    const part = editHunks(str(e, 'old_string', 'oldString') ?? '', str(e, 'new_string', 'newString') ?? '');
    // Separate edits sit at unknown distances from each other.
    part.hunks.forEach((h, i) => hunks.push({ ...h, skippedBefore: i === 0 ? null : h.skippedBefore }));
  }
  return [model(argPath(record), 'modified', hunks, false)];
}

function writeDiff(record: Record<string, unknown>): FileDiffModel[] | null {
  const content = str(record, 'content', 'text', 'value', 'file_text');
  if (content === null) return null;
  const lines: DiffLine[] = diffLines('', content);
  const hunk: Hunk = { oldStart: 0, oldLines: 0, newStart: 1, newLines: lines.length, lines, skippedBefore: 0 };
  return [model(argPath(record), 'added', lines.length ? [hunk] : [], true)];
}

function patchDiff(record: Record<string, unknown>): FileDiffModel[] | null {
  const text = str(record, 'patch', 'diff', 'input');
  if (!text || !text.trim()) return null;
  const parsed = parsePatch(text);
  if (parsed.length === 0) return null;
  const fallback = argPath(record);
  return parsed.map((file) =>
    model(
      (parsed.length === 1 && fallback) || file.newPath || file.oldPath || fallback,
      file.status,
      file.hunks,
      file.lineNumbers,
    ),
  );
}

const VERBS: Record<DiffKindId, DiffVerb> = { edit: 'Edit', multiedit: 'Edit', write: 'Write', patch: 'Patch' };

/** Builds the diff for a file-mutating tool call, or null when it is not one (or args are unusable). */
export function toolDiffFor(name: string, args: unknown): ToolDiff | null {
  const kind = DIFF_TOOLS[name];
  if (!kind) return null;
  const record = parseArgs(args);
  if (!record) return null;
  const files =
    kind === 'edit'
      ? editDiff(record)
      : kind === 'multiedit'
        ? multiEditDiff(record)
        : kind === 'write'
          ? writeDiff(record)
          : patchDiff(record);
  if (!files) return null;
  return { verb: VERBS[kind], files, stats: total(files), replaceAll: record.replace_all === true };
}

/** Compact display path: keeps the last three segments of long paths. */
export function shortPath(path: string): string {
  const parts = pathSegments(path);
  if (parts.length <= 3) return path;
  const sep = pathSeparator(path);
  return `…${sep}${parts.slice(-3).join(sep)}`;
}
