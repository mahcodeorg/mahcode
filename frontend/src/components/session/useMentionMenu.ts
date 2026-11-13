import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react';
import { activeMention, applyMention, mentionMatches, type Mention, type MentionItem } from '../../lib/mentions';

export type MentionCatalogState =
  | { status: 'idle' | 'loading' }
  | { status: 'ready'; items: MentionItem[] }
  | { status: 'error'; message: string };

/**
 * `@` autocomplete state for the composer (TUI `app_skills.rs`): tracks the
 * token under the caret, lazily (re)loads the catalog each time the popup
 * opens, and owns ↑/↓, Enter/Tab and Esc while it is shown.
 */
export function useMentionMenu({
  text,
  caret,
  enabled,
  load,
  onApply,
}: {
  text: string;
  caret: number;
  enabled: boolean;
  load?: () => Promise<MentionItem[]>;
  /** Writes the new buffer and moves the caret. */
  onApply: (text: string, cursor: number) => void;
}) {
  const mention: Mention | null = enabled && load ? activeMention(text, caret) : null;
  const [catalog, setCatalog] = useState<MentionCatalogState>({ status: 'idle' });
  const [dismissedAt, setDismissedAt] = useState<number | null>(null);
  const [selection, setSelection] = useState<{ key: string; index: number }>({ key: '', index: 0 });
  const loadRef = useRef(load);
  loadRef.current = load;

  const active = mention !== null;
  const start = mention?.start ?? null;
  const open = mention !== null && dismissedAt !== start;

  // Reload whenever the popup (re)appears, keeping the previous list meanwhile.
  useEffect(() => {
    if (!open || !loadRef.current) return;
    let cancelled = false;
    setCatalog((prev) => (prev.status === 'ready' ? prev : { status: 'loading' }));
    loadRef.current().then(
      (items) => !cancelled && setCatalog({ status: 'ready', items }),
      (error: unknown) =>
        !cancelled &&
        setCatalog((prev) =>
          prev.status === 'ready' ? prev : { status: 'error', message: error instanceof Error ? error.message : 'Could not load skills' },
        ),
    );
    return () => {
      cancelled = true;
    };
  }, [open]);

  useEffect(() => {
    if (!active) setDismissedAt(null);
  }, [active]);

  const query = mention?.query ?? '';
  const matches = useMemo(() => (catalog.status === 'ready' ? mentionMatches(catalog.items, query) : []), [catalog, query]);
  // A new token or query highlights the top match again (TUI refresh_skill_suggestions).
  const key = `${start}:${query}`;
  const selected = selection.key === key ? Math.min(selection.index, Math.max(0, matches.length - 1)) : 0;
  const setSelected = (index: number) => setSelection({ key, index });

  const pick = (item: MentionItem) => {
    if (!mention) return;
    const next = applyMention(text, mention, item.name);
    onApply(next.text, next.cursor);
  };

  /** Returns true when the key was consumed by the popup. */
  const onKey = (e: KeyboardEvent<HTMLTextAreaElement>): boolean => {
    if (!open) return false;
    switch (e.key) {
      case 'Escape':
        setDismissedAt(start);
        return true;
      case 'ArrowUp':
        setSelected(Math.max(0, selected - 1));
        return true;
      case 'ArrowDown':
        setSelected(Math.min(Math.max(0, matches.length - 1), selected + 1));
        return true;
      case 'Tab':
      case 'Enter': {
        if (e.key === 'Enter' && (e.shiftKey || e.nativeEvent.isComposing)) return false;
        const item = matches[selected];
        if (item) {
          pick(item);
          return true;
        }
        // No match: Enter closes the popup and submits (TUI); Tab stays put.
        if (e.key === 'Enter') setDismissedAt(start);
        return e.key === 'Tab';
      }
      default:
        return false;
    }
  };

  return {
    open,
    catalog,
    matches,
    selected,
    setSelected,
    pick,
    onKey,
    dismiss: () => setDismissedAt(start),
  };
}
