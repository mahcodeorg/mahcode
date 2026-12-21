// Pure view-model helpers for the Changes tab: file grouping, status badges,
// unified diff conversion for `DiffView`, and commit-submit gating.

import type { GitDiffScope, GitStatusFile } from '../../api/gitReview';
import { diffStats } from '../../lib/diff';
import { parsePatch } from '../../lib/patch';
import type { FileDiffModel } from '../session/tools/fileChanges';

export type ChangeScope = Extract<GitDiffScope, 'staged' | 'unstaged'>;

export interface ChangeEntry {
  path: string;
  code: string;
  scope: ChangeScope;
  renamedFrom?: string;
}

export interface PartitionedChanges {
  staged: ChangeEntry[];
  unstaged: ChangeEntry[];
}

function isUnmodifiedCode(code: string): boolean {
  return code === ' ' || code === '.' || code === '';
}

/** Splits `git status --porcelain=v2` entries into Staged and Unstaged lists. */
export function partitionStatusFiles(files: readonly GitStatusFile[]): PartitionedChanges {
  const staged: ChangeEntry[] = [];
  const unstaged: ChangeEntry[] = [];

  for (const file of files) {
    const isUntracked = file.x === '?' && file.y === '?';
    if (!isUntracked && !isUnmodifiedCode(file.x) && file.x !== '?') {
      staged.push({
        path: file.path,
        code: file.x,
        scope: 'staged',
        renamedFrom: file.renamed_from,
      });
    }
    if (isUntracked) {
      unstaged.push({
        path: file.path,
        code: '?',
        scope: 'unstaged',
      });
    } else if (!isUnmodifiedCode(file.y)) {
      unstaged.push({
        path: file.path,
        code: file.y,
        scope: 'unstaged',
      });
    }
  }

  return { staged, unstaged };
}

/** Tailwind text color class for a git status letter. */
export function statusToneClass(code: string): string {
  switch (code) {
    case 'A':
    case '?':
      return 'text-[#587c0c] dark:text-[#81b88b]';
    case 'D':
      return 'text-[#ad0707] dark:text-[#c74e39]';
    case 'M':
    case 'R':
    case 'C':
    case 'T':
    case 'U':
    default:
      return 'text-[#895503] dark:text-[#e2c08d]';
  }
}

/** Human-readable status label for tooltips and screen readers. */
export function statusLabel(code: string): string {
  switch (code) {
    case 'A':
      return 'Added';
    case 'M':
      return 'Modified';
    case 'D':
      return 'Deleted';
    case 'R':
      return 'Renamed';
    case 'C':
      return 'Copied';
    case '?':
      return 'Untracked';
    case 'U':
      return 'Unmerged';
    default:
      return 'Changed';
  }
}

/** Parses unified diff text from `GET .../git/diff` into `DiffView` models. */
export function toFileDiffModels(diffText: string, fallbackPath = ''): FileDiffModel[] {
  if (!diffText.trim()) return [];
  const parsed = parsePatch(diffText);
  return parsed.map((file) => ({
    path: file.newPath ?? file.oldPath ?? fallbackPath,
    status: file.status,
    hunks: file.hunks,
    lineNumbers: file.lineNumbers,
    skippedAfter: 0,
    stats: diffStats(file.hunks.flatMap((h) => h.lines)),
  }));
}

/** Commit is allowed only when message is non-blank, at least one file is staged, and not busy. */
export function canSubmitCommit(message: string, stagedCount: number, busy: boolean): boolean {
  return !busy && stagedCount > 0 && message.trim().length > 0;
}
