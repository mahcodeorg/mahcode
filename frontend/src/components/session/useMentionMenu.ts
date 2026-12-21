import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react';
import type { FileMatch } from '../../api/files';
import {
  activeMention,
  activePathMention,
  applyMention,
  mentionMatches,
  type Mention,
  type MentionItem,
} from '../../lib/mentions';

export const FILE_SEARCH_DEBOUNCE_MS = 120;
export const FILE_SEARCH_MENU_LIMIT = 20;

export type MentionCatalogState =
  | { status: 'idle' | 'loading' }
  | { status: 'ready'; items: MentionItem[] }
  | { status: 'error'; message: string };

/**
 * `@` autocomplete state for the composer (TUI `app_skills.rs`): tracks the
 * token under the caret, lazily (re)loads the skill/agent catalog and
 * debounces workspace file search while open, and owns ↑/↓, Enter/Tab and Esc.
 */
export function useMentionMenu({
  text,
  caret,
  enabled,
  load,
  searchFiles,
  onApply,
}: {
  text: string;
  caret: number;
  enabled: boolean;
  load?: () => Promise<MentionItem[]>;
  searchFiles?: (q: string) => Promise<FileMatch[]>;
  /** Writes the new buffer and moves the caret. */
  onApply: (text: string, cursor: number) => void;
}) {
  const nameMention: Mention | null = enabled && load ? activeMention(text, caret) : null;
  const pathMention: Mention | null = enabled && searchFiles ? activePathMention(text, caret) : null;
  const mention: Mention | null = pathMention ?? nameMention;

  const [catalog, setCatalog] = useState<MentionCatalogState>({ status: 'idle' });
  const [fileItems, setFileItems] = useState<MentionItem[]>([]);
  const [dismissedAt, setDismissedAt] = useState<number | null>(null);
  const [selection, setSelection] = useState<{ key: string; index: number }>({ key: '', index: 0 });

  const loadRef = useRef(load);
  loadRef.current = load;
  const searchFilesRef = useRef(searchFiles);
  searchFilesRef.current = searchFiles;
  const fileReqSeqRef = useRef(0);

  const active = mention !== null;
  const start = mention?.start ?? null;
  const open = mention !== null && dismissedAt !== start;
  const hasNameToken = nameMention !== null;
  const hasPathToken = pathMention !== null;
  const pathQuery = pathMention?.query ?? '';

  // Reload whenever the popup (re)appears for a name token, keeping the previous list meanwhile.
  useEffect(() => {
    if (!open || !hasNameToken || !loadRef.current) return;
    let cancelled = false;
    setCatalog((prev) => (prev.status === 'ready' ? prev : { status: 'loading' }));
    loadRef.current().then(
      (items) => !cancelled && setCatalog({ status: 'ready', items }),
      (error: unknown) =>
        !cancelled &&
        setCatalog((prev) =>
          prev.status === 'ready'
            ? prev
            : { status: 'error', message: error instanceof Error ? error.message : 'Could not load skills' },
        ),
    );
    return () => {
      cancelled = true;
    };
  }, [open, hasNameToken]);

  // Debounced workspace file search while open on a path token.
  useEffect(() => {
    if (!open || !hasPathToken || !searchFilesRef.current) {
      fileReqSeqRef.current += 1;
      setFileItems([]);
      return;
    }

    let cancelled = false;
    const seq = ++fileReqSeqRef.current;
    const timer = setTimeout(() => {
      const fn = searchFilesRef.current;
      if (!fn || cancelled || seq !== fileReqSeqRef.current) return;
      fn(pathQuery).then(
        (results) => {
          if (cancelled || seq !== fileReqSeqRef.current) return;
          const mapped: MentionItem[] = results.slice(0, FILE_SEARCH_MENU_LIMIT).map((entry) => ({
            kind: entry.kind,
            name: entry.path,
            description: '',
          }));
          setFileItems(mapped);
        },
        () => {
          if (cancelled || seq !== fileReqSeqRef.current) return;
          setFileItems([]);
        },
      );
    }, FILE_SEARCH_DEBOUNCE_MS);

    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [open, hasPathToken, pathQuery, searchFiles]);

  useEffect(() => {
    if (!active) setDismissedAt(null);
  }, [active]);

  const nameQuery = nameMention?.query ?? '';
  const query = mention?.query ?? '';
  const matches = useMemo(() => {
    const catalogMatches =
      hasNameToken && catalog.status === 'ready' ? mentionMatches(catalog.items, nameQuery) : [];
    const files = hasPathToken ? fileItems : [];
    return [...catalogMatches, ...files];
  }, [hasNameToken, catalog, nameQuery, hasPathToken, fileItems]);

  // A new token or query highlights the top match again (TUI refresh_skill_suggestions).
  const key = `${start}:${query}`;
  const selected = selection.key === key ? Math.min(selection.index, Math.max(0, matches.length - 1)) : 0;
  const setSelected = (index: number) => setSelection({ key, index });

  const pick = (item: MentionItem) => {
    if (!mention) return;
    const next = applyMention(text, mention, item);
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
