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
    <div data-testid="inline-diff-panel" className="border-t border-neutral-200 dark:border-white/[0.07]">
      <div className="flex items-center justify-between gap-2 bg-neutral-100/80 px-3 py-1.5 text-[11px] dark:bg-white/[0.04]">
        <div className="flex min-w-0 items-center gap-2">
          <span className="truncate font-mono font-medium text-neutral-800 dark:text-neutral-200">
            {selected.path}
          </span>
          <span className="rounded bg-neutral-200/80 px-1.5 py-0.5 text-[10px] uppercase text-neutral-600 dark:bg-white/10 dark:text-neutral-300">
            {selected.scope}
          </span>
        </div>
        <button
          type="button"
          aria-label="Close diff"
          onClick={onClose}
          className="rounded p-0.5 text-neutral-500 hover:bg-neutral-200 hover:text-neutral-900 dark:text-neutral-400 dark:hover:bg-white/10 dark:hover:text-neutral-100"
        >
          <X size={12} />
        </button>
      </div>

      {diffLoading ? (
        <div className="flex items-center gap-2 px-3 py-4 text-[12px] text-neutral-500 dark:text-neutral-400">
          <Loader2 size={13} className="animate-spin" />
          <span>Loading diff…</span>
        </div>
      ) : diffError ? (
        <div role="alert" className="px-3 py-3 text-[12px] text-red-600 dark:text-red-400">
          {diffError}
        </div>
      ) : diff ? (
        <div className="p-2">
          {diff.truncated ? (
            <div
              data-testid="diff-truncated-notice"
              className="mb-2 flex items-center gap-1.5 rounded border border-amber-300 bg-amber-50 px-2.5 py-1 text-[11px] text-amber-800 dark:border-amber-500/30 dark:bg-amber-950/40 dark:text-amber-200"
            >
              <AlertTriangle size={12} className="shrink-0" />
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
            <div className="px-2 py-3 text-[12px] text-neutral-500 dark:text-neutral-400">
              No line changes
            </div>
          )}
        </div>
      ) : null}
    </div>
  );
}
