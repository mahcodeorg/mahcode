import { clsx } from 'clsx';
import { Fragment, memo, useMemo, useState, type ReactNode } from 'react';
import type { DiffKind } from '../../../lib/diff';
import { buildRows, type DiffRow } from './diffRows';
import type { FileDiffModel } from './fileChanges';
import './diff.css';

export interface DiffLineTarget {
  line: number;
  kind: DiffKind;
  oldNo: number | null;
  newNo: number | null;
}

export interface DiffViewProps {
  file: FileDiffModel;
  dimmed?: boolean;
  /** Optional hover/click gutter action (e.g. add review note) for numbered lines. */
  onGutterAdd?: (target: DiffLineTarget, shiftKey: boolean) => void;
  /** Optional extra content rendered directly below a diff line (e.g. note popover/markers). */
  renderAfterLine?: (target: DiffLineTarget) => ReactNode;
}

/** Rows shown before the "Show N more lines" button. */
export const DIFF_PREVIEW_ROWS = 60;

const MARKER = { add: '+', del: '−', context: ' ' } as const;

function digits(rows: DiffRow[], key: 'oldNo' | 'newNo'): number {
  let max = 0;
  for (const row of rows) if (row.type === 'line' && row[key] !== null) max = Math.max(max, row[key] as number);
  return max === 0 ? 0 : String(max).length;
}

/** Unified git-style diff for one file: line-number gutters, +/− markers, syntax colors, word marks. */
export const DiffView = memo(function DiffView({
  file,
  dimmed,
  onGutterAdd,
  renderAfterLine,
}: DiffViewProps) {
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
          {visible.map((row, i) => {
            if (row.type === 'sep') {
              return (
                <div key={i} className="diff-row diff-sep">
                  <span className="diff-sep-label">{row.label}</span>
                </div>
              );
            }
            const lineNo = row.newNo ?? row.oldNo;
            const target: DiffLineTarget | null =
              lineNo !== null
                ? { line: lineNo, kind: row.kind, oldNo: row.oldNo, newNo: row.newNo }
                : null;
            return (
              <Fragment key={i}>
                <div className={`diff-row diff-${row.kind}`}>
                  <span className="diff-gutter" aria-hidden={onGutterAdd ? undefined : 'true'}>
                    {onGutterAdd && target ? (
                      <button
                        type="button"
                        className="diff-gutter-add"
                        title={`Add note on line ${target.line} (Shift+click for range)`}
                        aria-label={`Add note on line ${target.line}`}
                        onClick={(e) => onGutterAdd(target, e.shiftKey)}
                      >
                        +
                      </button>
                    ) : null}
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
                    {row.kind !== 'context' && (
                      <span className="sr-only">{row.kind === 'add' ? 'added: ' : 'removed: '}</span>
                    )}
                    {row.segments.length === 0
                      ? '​'
                      : row.segments.map((seg, j) => (
                          <span key={j} className={clsx(seg.cls, seg.marked && 'diff-word')}>
                            {seg.text}
                          </span>
                        ))}
                  </span>
                </div>
                {renderAfterLine && target ? renderAfterLine(target) : null}
              </Fragment>
            );
          })}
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
