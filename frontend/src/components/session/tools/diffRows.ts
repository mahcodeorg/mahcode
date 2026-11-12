// Flattens a file diff into display rows: hunk separators plus syntax-highlighted
// lines with intra-line word marks on paired removed/added lines.

import { pairChangedLines, wordDiff, type DiffKind, type DiffLine, type Hunk } from '../../../lib/diff';
import { highlightLines, languageForPath, markRanges, type Segment } from '../../../lib/highlight';
import type { FileDiffModel } from './fileChanges';

export type MarkedSegment = Segment & { marked: boolean };

export type DiffRow =
  | { type: 'sep'; label: string }
  | { type: 'line'; kind: DiffKind; oldNo: number | null; newNo: number | null; segments: MarkedSegment[] };

function plural(n: number): string {
  return `${n} unchanged line${n === 1 ? '' : 's'}`;
}

function hunkHeader(h: Hunk): string {
  return `@@ -${h.oldStart},${h.oldLines} +${h.newStart},${h.newLines} @@`;
}

/** Separator shown before a hunk, or null when nothing is hidden there. */
export function separatorLabel(hunk: Hunk, index: number, numbered: boolean): string | null {
  const skipped = hunk.skippedBefore;
  if (numbered) {
    if (index === 0 && !skipped) return null;
    return skipped ? `${hunkHeader(hunk)}  ⋯ ${plural(skipped)}` : hunkHeader(hunk);
  }
  if (skipped === null) return index === 0 ? null : '⋯';
  return skipped > 0 ? `⋯ ${plural(skipped)}` : null;
}

export function buildRows(file: FileDiffModel): DiffRow[] {
  const lines: DiffLine[] = file.hunks.flatMap((h) => h.lines);
  const lang = languageForPath(file.path);
  const oldSide = lines.filter((l) => l.kind !== 'add');
  const newSide = lines.filter((l) => l.kind !== 'del');
  const oldHl = highlightLines(
    oldSide.map((l) => l.text),
    lang,
  );
  const newHl = highlightLines(
    newSide.map((l) => l.text),
    lang,
  );
  const segmentsOf = new Map<DiffLine, Segment[]>();
  oldSide.forEach((l, i) => segmentsOf.set(l, oldHl[i] ?? []));
  newSide.forEach((l, i) => segmentsOf.set(l, newHl[i] ?? []));

  const pairs = pairChangedLines(lines);
  const rows: DiffRow[] = [];
  file.hunks.forEach((hunk, index) => {
    const label = separatorLabel(hunk, index, file.lineNumbers);
    if (label) rows.push({ type: 'sep', label });
    for (const line of hunk.lines) {
      const segments = segmentsOf.get(line) ?? [];
      let ranges: Array<[number, number]> = [];
      const partner = pairs.get(line);
      if (partner && line.kind !== 'context') {
        const wd = line.kind === 'del' ? wordDiff(line.text, partner.text) : wordDiff(partner.text, line.text);
        if (wd) ranges = line.kind === 'del' ? wd.old : wd.new;
      }
      rows.push({ type: 'line', kind: line.kind, oldNo: line.oldNo, newNo: line.newNo, segments: markRanges(segments, ranges) });
    }
  });
  if (file.skippedAfter > 0) rows.push({ type: 'sep', label: `⋯ ${plural(file.skippedAfter)}` });
  return rows;
}
