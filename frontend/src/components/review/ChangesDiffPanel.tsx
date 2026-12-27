import { AlertTriangle, Loader2, X } from 'lucide-react';
import type { GitDiffResponse, ReviewNote } from '../../api/gitReview';
import { DiffView, type DiffLineTarget } from '../session/tools/DiffView';
import type { FileDiffModel } from '../session/tools/fileChanges';
import type { SelectedChange } from './ChangesFileList';
import { InlineNoteMarker, InlineNotePopover, type NoteDraft } from './InlineNoteWidget';

export interface ChangesDiffPanelProps {
  selected: SelectedChange;
  diff: GitDiffResponse | null;
  diffModels: FileDiffModel[];
  diffLoading: boolean;
  diffError: string | null;
  fileNotes: ReviewNote[];
  noteDraft: NoteDraft | null;
  noteSaving: boolean;
  noteError: string | null;
  onClose: () => void;
  onGutterAdd: (target: DiffLineTarget, shiftKey: boolean) => void;
  onNoteDraftChange: (body: string) => void;
  onSaveNote: () => void;
  onCancelNote: () => void;
  onDeleteNote: (noteId: string) => void;
}

/** Inline diff panel below the file list, with truncated notice and gutter review-note popover. */
export function ChangesDiffPanel({
  selected,
  diff,
  diffModels,
  diffLoading,
  diffError,
  fileNotes,
  noteDraft,
  noteSaving,
  noteError,
  onClose,
  onGutterAdd,
  onNoteDraftChange,
  onSaveNote,
  onCancelNote,
  onDeleteNote,
}: ChangesDiffPanelProps) {
  const renderAfterLine = (target: DiffLineTarget) => {
    const lineNotes = fileNotes.filter((n) => n.line === target.line);
    const showPopover = noteDraft?.line === target.line;
    if (lineNotes.length === 0 && !showPopover) return null;
    return (
      <>
        {lineNotes.map((note) => (
          <InlineNoteMarker key={note.id} note={note} onDelete={onDeleteNote} />
        ))}
        {showPopover && noteDraft ? (
          <InlineNotePopover
            draft={noteDraft}
            saving={noteSaving}
            error={noteError}
            onChange={onNoteDraftChange}
            onSave={onSaveNote}
            onCancel={onCancelNote}
          />
        ) : null}
      </>
    );
  };

  return (
    <div data-testid="inline-diff-panel" className="min-w-0 border-t border-border/60">
      <div className="flex items-center justify-between gap-2 bg-fg/[0.04] px-3 py-1.5 text-[11px]">
        <div className="flex min-w-0 items-center gap-2">
          <span className="truncate font-mono font-medium text-fg">
            {selected.path}
          </span>
          <span className="rounded bg-fg/[0.07] px-1.5 py-0.5 text-[10px] font-medium uppercase text-muted">
            {selected.scope}
          </span>
        </div>
        <button
          type="button"
          aria-label="Close diff"
          onClick={onClose}
          className="inline-flex h-11 w-11 shrink-0 items-center justify-center rounded-md text-faint transition-colors hover:bg-fg/[0.08] hover:text-fg focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/35 sm:h-6 sm:w-6"
        >
          <X size={12} aria-hidden />
        </button>
      </div>

      {diffLoading ? (
        <div className="flex items-center gap-2 px-3 py-4 text-[12px] text-muted">
          <Loader2 size={13} className="animate-spin text-faint" aria-hidden />
          <span>Loading diff…</span>
        </div>
      ) : diffError ? (
        <div role="alert" className="px-3 py-3 text-[12px] text-danger">
          {diffError}
        </div>
      ) : diff ? (
        <div className="p-2">
          {diff.truncated ? (
            <div
              data-testid="diff-truncated-notice"
              className="mb-2 flex items-center gap-1.5 rounded-md border border-warn/30 bg-warn/10 px-2.5 py-1.5 text-[11px] text-warn"
            >
              <AlertTriangle size={12} className="shrink-0" aria-hidden />
              <span>Diff truncated at 512 KiB.</span>
            </div>
          ) : null}
          {diffModels.length > 0 ? (
            <div className="space-y-2">
              {diffModels.map((model, idx) => (
                <DiffView
                  key={`${model.path}-${idx}`}
                  file={model}
                  onGutterAdd={onGutterAdd}
                  renderAfterLine={renderAfterLine}
                />
              ))}
            </div>
          ) : (
            <div className="px-2 py-3 text-[12px] text-faint">
              No line changes
            </div>
          )}
        </div>
      ) : null}
    </div>
  );
}
