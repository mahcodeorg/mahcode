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
      className="mx-2 my-1 flex items-start justify-between gap-2 rounded-md border border-warn/30 bg-warn/10 px-2.5 py-1.5 font-sans text-[12px] text-fg"
    >
      <div className="min-w-0 flex-1">
        <span className="mr-1.5 font-mono text-[10px] font-semibold uppercase text-warn">
          L{formatNoteLineRange(note)}
        </span>
        <span className="whitespace-pre-wrap">{note.body}</span>
      </div>
      {onDelete ? (
        <button
          type="button"
          aria-label={`Delete note ${note.id}`}
          onClick={() => onDelete(note.id)}
          className="inline-flex h-11 w-11 shrink-0 items-center justify-center rounded-md text-faint transition-colors hover:bg-danger/10 hover:text-danger focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/35 sm:h-6 sm:w-6"
        >
          <Trash2 size={12} aria-hidden />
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
      className="mx-2 my-1.5 rounded-lg border border-border/70 bg-panel p-2.5 font-sans shadow-floating"
    >
      <div className="mb-1.5 flex items-center justify-between text-[11px] font-medium text-muted">
        <span className="inline-flex items-center gap-1.5">
          <MessageSquarePlus size={12} aria-hidden />
          <span>Add note for the agent</span>
        </span>
        <span className="font-mono text-[10px] text-faint">
          {lineLabel}
        </span>
      </div>

      {error ? (
        <div role="alert" className="mb-1.5 text-[11px] text-danger">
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
        className="w-full resize-none rounded-md border border-input-border bg-surface px-2.5 py-1.5 text-[12px] text-fg placeholder:text-faint transition-colors focus:border-accent/60 focus:outline-none focus:ring-2 focus:ring-accent/15 disabled:opacity-50"
      />

      <div className="mt-1.5 flex justify-end gap-1.5">
        <button
          type="button"
          onClick={onCancel}
          className="inline-flex min-h-[44px] items-center rounded-md px-2.5 text-[11px] font-medium text-muted transition-colors hover:bg-fg/[0.06] hover:text-fg focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/35 sm:min-h-[26px]"
        >
          Cancel
        </button>
        <button
          type="button"
          disabled={saving || draft.body.trim().length === 0}
          onClick={onSave}
          className="inline-flex min-h-[44px] items-center rounded-md bg-accent px-2.5 text-[11px] font-medium text-accent-fg transition-colors hover:bg-accent/90 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40 disabled:cursor-not-allowed disabled:opacity-40 sm:min-h-[26px]"
        >
          {saving ? 'Saving…' : 'Add note'}
        </button>
      </div>
    </div>
  );
}
