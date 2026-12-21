import { MessageSquarePlus, Trash2 } from 'lucide-react';
import type { ReviewNote } from '../../api/gitReview';
import { formatNoteLineRange } from './NotesTab';

export interface NoteDraft {
  startLine: number | null;
  line: number;
  body: string;
}

export interface InlineNoteMarkerProps {
  note: ReviewNote;
  onDelete?: (noteId: string) => void;
}

/** Compact inline marker rendered under a diff line for an existing review note. */
export function InlineNoteMarker({ note, onDelete }: InlineNoteMarkerProps) {
  return (
    <div
      data-testid={`inline-note-${note.id}`}
      className="mx-2 my-1 flex items-start justify-between gap-2 rounded border border-amber-300/70 bg-amber-50/80 px-2.5 py-1.5 font-sans text-[12px] text-neutral-900 dark:border-amber-500/30 dark:bg-amber-950/30 dark:text-neutral-100"
    >
      <div className="min-w-0 flex-1">
        <span className="mr-1.5 font-mono text-[10px] font-semibold uppercase text-amber-800 dark:text-amber-300">
          L{formatNoteLineRange(note)}
        </span>
        <span className="whitespace-pre-wrap">{note.body}</span>
      </div>
      {onDelete ? (
        <button
          type="button"
          aria-label={`Delete note ${note.id}`}
          onClick={() => onDelete(note.id)}
          className="shrink-0 rounded p-0.5 text-neutral-500 hover:bg-red-500/15 hover:text-red-600 dark:text-neutral-400 dark:hover:text-red-400"
        >
          <Trash2 size={12} />
        </button>
      ) : null}
    </div>
  );
}

export interface InlineNotePopoverProps {
  draft: NoteDraft;
  saving?: boolean;
  error?: string | null;
  onChange: (body: string) => void;
  onSave: () => void;
  onCancel: () => void;
}

/** Inline popover rendered below a diff line when adding a review note (§7). */
export function InlineNotePopover({
  draft,
  saving = false,
  error = null,
  onChange,
  onSave,
  onCancel,
}: InlineNotePopoverProps) {
  const lineLabel =
    draft.startLine !== null && draft.startLine !== draft.line
      ? `Lines ${draft.startLine}-${draft.line}`
      : `Line ${draft.line}`;

  return (
    <div
      data-testid="inline-note-popover"
      className="mx-2 my-1.5 rounded-md border border-neutral-300 bg-white p-2.5 font-sans shadow-sm dark:border-white/15 dark:bg-[#222]"
    >
      <div className="mb-1.5 flex items-center justify-between text-[11px] font-medium text-neutral-700 dark:text-neutral-300">
        <span className="inline-flex items-center gap-1.5">
          <MessageSquarePlus size={12} />
          <span>Add note for the agent</span>
        </span>
        <span className="font-mono text-[10px] text-neutral-500 dark:text-neutral-400">
          {lineLabel}
        </span>
      </div>

      {error ? (
        <div role="alert" className="mb-1.5 text-[11px] text-red-600 dark:text-red-400">
          {error}
        </div>
      ) : null}

      <textarea
        rows={2}
        value={draft.body}
        disabled={saving}
        onChange={(e) => onChange(e.target.value)}
        placeholder="Describe what should change…"
        aria-label="Review note body"
        className="w-full resize-none rounded border border-neutral-200 bg-white px-2 py-1 text-[12px] text-neutral-900 placeholder:text-neutral-400 focus:border-neutral-400 focus:outline-none dark:border-white/15 dark:bg-[#171717] dark:text-neutral-100"
      />

      <div className="mt-1.5 flex justify-end gap-1.5">
        <button
          type="button"
          onClick={onCancel}
          className="rounded px-2 py-1 text-[11px] text-neutral-600 hover:bg-neutral-100 dark:text-neutral-300 dark:hover:bg-white/10"
        >
          Cancel
        </button>
        <button
          type="button"
          disabled={saving || draft.body.trim().length === 0}
          onClick={onSave}
          className="rounded bg-neutral-900 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-neutral-800 disabled:cursor-not-allowed disabled:opacity-40 dark:bg-neutral-200 dark:text-neutral-900 dark:hover:bg-white"
        >
          {saving ? 'Saving…' : 'Add note'}
        </button>
      </div>
    </div>
  );
}
