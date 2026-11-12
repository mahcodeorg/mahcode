import { clsx } from 'clsx';
import { memo, useMemo, useState } from 'react';
import { buildRows, type DiffRow } from './diffRows';
import type { FileDiffModel } from './fileChanges';
import './diff.css';

/** Rows shown before the "Show N more lines" button. */
export const DIFF_PREVIEW_ROWS = 60;

const MARKER = { add: '+', del: '−', context: ' ' } as const;

function digits(rows: DiffRow[], key: 'oldNo' | 'newNo'): number {
  let max = 0;
  for (const row of rows) if (row.type === 'line' && row[key] !== null) max = Math.max(max, row[key] as number);
  return max === 0 ? 0 : String(max).length;
}

/** Unified git-style diff for one file: line-number gutters, +/− markers, syntax colors, word marks. */
export const DiffView = memo(function DiffView({ file, dimmed }: { file: FileDiffModel; dimmed?: boolean }) {
  const rows = useMemo(() => buildRows(file), [file]);
  const [showAll, setShowAll] = useState(false);
  const oldDigits = file.lineNumbers ? digits(rows, 'oldNo') : 0;
  const newDigits = file.lineNumbers ? digits(rows, 'newNo') : 0;
  const visible = showAll ? rows : rows.slice(0, DIFF_PREVIEW_ROWS);
  const hidden = rows.length - visible.length;

  if (rows.length === 0) {
    return <div className="diff-view diff-empty">No line changes</div>;
  }

  return (
    <div className={clsx('diff-view', dimmed && 'diff-dimmed')}>
      <div className="diff-scroll scroll-thin" role="group" aria-label={`Diff of ${file.path || 'file'}`}>
        <div className="diff-table">
          {visible.map((row, i) =>
            row.type === 'sep' ? (
              <div key={i} className="diff-row diff-sep">
                <span className="diff-sep-label">{row.label}</span>
              </div>
            ) : (
              <div key={i} className={`diff-row diff-${row.kind}`}>
                <span className="diff-gutter" aria-hidden="true">
                  {oldDigits > 0 && (
                    <span className="diff-num" style={{ width: `${oldDigits + 1}ch` }}>
                      {row.oldNo ?? ''}
                    </span>
                  )}
                  {newDigits > 0 && (
                    <span className="diff-num" style={{ width: `${newDigits + 1}ch` }}>
                      {row.newNo ?? ''}
                    </span>
                  )}
                  <span className="diff-marker">{MARKER[row.kind]}</span>
                </span>
                <span className="diff-code">
                  {row.kind !== 'context' && <span className="sr-only">{row.kind === 'add' ? 'added: ' : 'removed: '}</span>}
                  {row.segments.length === 0
                    ? '​'
                    : row.segments.map((seg, j) => (
                        <span key={j} className={clsx(seg.cls, seg.marked && 'diff-word')}>
                          {seg.text}
                        </span>
                      ))}
                </span>
              </div>
            ),
          )}
        </div>
      </div>
      {hidden > 0 && (
        <button type="button" className="diff-more" onClick={() => setShowAll(true)}>
          Show {hidden.toLocaleString()} more line{hidden === 1 ? '' : 's'}
        </button>
      )}
    </div>
  );
});
