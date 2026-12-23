import { useId } from 'react';
import { CONTEXT_SECTIONS, type BotContextItem, type BotContextSection } from '../../../../api/botContext';
import { Button, inputClass } from '../../../ui/primitives';
import { SECTION_LABELS } from './contextText';

/** An unsaved add or edit. It lives above the list, so refreshes never drop it. */
export interface ItemDraft {
  /** The item as it was when editing began; null for a new item. */
  base: BotContextItem | null;
  section: BotContextSection;
  text: string;
  pinned: boolean;
}

export function draftDirty(draft: ItemDraft | null): boolean {
  if (!draft) return false;
  if (!draft.base) return draft.text.trim().length > 0;
  return draft.text !== draft.base.text || draft.section !== draft.base.section;
}

export function ContextItemEditor({
  draft,
  current,
  busy,
  error,
  onChange,
  onSave,
  onCancel,
}: {
  draft: ItemDraft;
  /** The same item as last fetched; undefined when it is gone. */
  current?: BotContextItem;
  busy: boolean;
  error: string | null;
  onChange: (draft: ItemDraft) => void;
  onSave: () => void;
  onCancel: () => void;
}) {
  const id = useId();
  const changed =
    draft.base && current && (current.text !== draft.base.text || current.section !== draft.base.section);
  return (
    <form
      aria-label={draft.base ? 'Edit item' : 'Add item'}
      className="space-y-2 rounded-lg border border-accent/40 bg-accent/5 p-3"
      onSubmit={(event) => {
        event.preventDefault();
        onSave();
      }}
    >
      <label htmlFor={`${id}-section`} className="block text-xs font-medium text-muted">
        Section
      </label>
      <select
        id={`${id}-section`}
        value={draft.section}
        onChange={(e) => onChange({ ...draft, section: e.target.value as BotContextSection })}
        className={inputClass}
      >
        {CONTEXT_SECTIONS.map((section) => (
          <option key={section} value={section}>
            {SECTION_LABELS[section]}
          </option>
        ))}
      </select>
      <label htmlFor={`${id}-text`} className="block text-xs font-medium text-muted">
        Text
      </label>
      <textarea
        id={`${id}-text`}
        rows={3}
        autoFocus
        value={draft.text}
        onChange={(e) => onChange({ ...draft, text: e.target.value })}
        className={`${inputClass} py-2`}
      />
      {!draft.base ? (
        <label className="flex min-h-[32px] items-center gap-2 text-xs text-muted">
          <input
            type="checkbox"
            checked={draft.pinned}
            onChange={(e) => onChange({ ...draft, pinned: e.target.checked })}
            className="h-4 w-4 accent-[rgb(var(--accent))]"
          />
          Pin, so background updates keep it
        </label>
      ) : (
        <p className="text-xs text-faint">Saving pins this item, so background updates keep it.</p>
      )}
      {changed ? (
        <p role="status" className="text-xs text-warn">
          This item changed while you were editing. Saving replaces it with your text.
        </p>
      ) : null}
      {draft.base && !current ? (
        <p role="status" className="text-xs text-warn">
          This item was removed while you were editing. Copy your text if you want to keep it.
        </p>
      ) : null}
      {error ? (
        <p role="alert" className="text-xs text-danger">
          {error}
        </p>
      ) : null}
      <div className="flex justify-end gap-2">
        <Button variant="ghost" onClick={onCancel} disabled={busy}>
          Cancel
        </Button>
        <Button variant="primary" type="submit" disabled={busy || !draft.text.trim()}>
          {draft.base ? 'Save' : 'Add item'}
        </Button>
      </div>
    </form>
  );
}
