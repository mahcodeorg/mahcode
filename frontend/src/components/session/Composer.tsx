import { clsx } from 'clsx';
import { ArrowUp, Square } from 'lucide-react';
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import { acceptOnEnter, filterCommands, resolveSelection, suggestionQuery, type CommandSuggestion, type SlashSelection } from '../../lib/commands';
import { SlashMenu } from './SlashMenu';

const MAX_HEIGHT_PX = 240;

/** True on devices whose primary pointer is coarse (phones/tablets): Enter inserts a newline there. */
function isTouchPrimary(): boolean {
  try {
    return window.matchMedia('(pointer: coarse)').matches;
  } catch {
    return false;
  }
}

export function Composer({
  running,
  disabled,
  placeholder,
  onSend,
  onStop,
  toolbar,
  draftKey,
  onCommand,
}: {
  running: boolean;
  disabled?: boolean;
  placeholder?: string;
  /** Returns false when the message could not be delivered (text is kept). */
  onSend: (text: string) => boolean;
  onStop: () => void;
  toolbar?: ReactNode;
  /** sessionStorage key for preserving an unsent draft per session. */
  draftKey: string;
  /** Runs a slash command; returns true when `content` was a command (it is then not sent). */
  onCommand?: (content: string) => boolean;
}) {
  const [text, setText] = useState(() => {
    try {
      return sessionStorage.getItem(draftKey) ?? '';
    } catch {
      return '';
    }
  });
  const ref = useRef<HTMLTextAreaElement>(null);
  const boxRef = useRef<HTMLDivElement>(null);
  // Selection is keyed by the query it was made for, so a new query always
  // starts at the top match — no effect race where Enter runs a stale row.
  const [selection, setSelection] = useState<SlashSelection>({ query: null, index: 0 });
  const [menuDismissed, setMenuDismissed] = useState(false);
  const query = onCommand ? suggestionQuery(text) : null;
  const matches = useMemo(() => (query === null ? [] : filterCommands(query)), [query]);
  const menuOpen = query !== null && !menuDismissed && !disabled;

  // New query → highlight the top match again (TUI refresh_suggestions).
  const selected = resolveSelection(selection, query, matches.length);
  const setSelected = (next: number | ((i: number) => number)) =>
    setSelection({ query, index: typeof next === 'function' ? next(selected) : next });
  useEffect(() => {
    if (query === null) setMenuDismissed(false);
  }, [query]);

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    el.style.height = 'auto';
    el.style.height = `${Math.min(el.scrollHeight, MAX_HEIGHT_PX)}px`;
  }, [text]);

  useEffect(() => {
    try {
      if (text) sessionStorage.setItem(draftKey, text);
      else sessionStorage.removeItem(draftKey);
    } catch {
      /* ignore */
    }
  }, [text, draftKey]);

  const submit = () => {
    const content = text.trim();
    if (!content || disabled) return;
    if (onCommand?.(content)) {
      setText('');
      return;
    }
    if (onSend(content)) setText('');
  };

  const setBuffer = (value: string) => {
    setText(value);
    requestAnimationFrame(() => {
      const el = ref.current;
      if (!el) return;
      el.focus();
      el.setSelectionRange(value.length, value.length);
    });
  };

  const accept = (suggestion: CommandSuggestion) => {
    const action = acceptOnEnter(suggestion);
    if ('prefill' in action) {
      setBuffer(action.prefill);
      return;
    }
    setText('');
    onCommand?.(action.execute);
  };

  /** Keys while the suggestions popup is open; returns true when consumed. */
  const onMenuKey = (e: KeyboardEvent<HTMLTextAreaElement>): boolean => {
    if (!menuOpen) return false;
    switch (e.key) {
      case 'Escape':
        // TUI: Esc dismisses the popup and clears the input.
        setText('');
        return true;
      case 'ArrowUp':
        setSelected((i) => Math.max(0, i - 1));
        return true;
      case 'ArrowDown':
        setSelected((i) => Math.min(Math.max(0, matches.length - 1), i + 1));
        return true;
      case 'Tab': {
        const pick = matches[selected];
        if (pick) setBuffer(pick.command);
        return true;
      }
      case 'Enter': {
        if (e.shiftKey || e.nativeEvent.isComposing) return false;
        const pick = matches[selected];
        if (!pick) return false; // falls through to submit → "unknown command"
        accept(pick);
        return true;
      }
      default:
        return false;
    }
  };

  const canSend = text.trim().length > 0 && !disabled;

  return (
    <div className="pb-safe shrink-0 bg-gradient-to-t from-bg via-bg to-bg/0 px-3 pt-2 sm:px-6">
      <div ref={boxRef} className="mx-auto mb-3 w-full max-w-3xl rounded-2xl border border-border bg-surface shadow-sm focus-within:border-accent/60">
        <textarea
          ref={ref}
          value={text}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => {
            if (onMenuKey(e)) {
              e.preventDefault();
              e.stopPropagation();
              return;
            }
            if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing && !isTouchPrimary()) {
              e.preventDefault();
              submit();
            }
          }}
          rows={1}
          placeholder={placeholder ?? (running ? 'Steer the current turn…' : 'Message mahcode…')}
          aria-label="Message"
          role="combobox"
          aria-expanded={menuOpen}
          aria-controls={menuOpen ? 'slash-menu' : undefined}
          aria-autocomplete="list"
          aria-activedescendant={menuOpen && matches[selected] ? `slash-${matches[selected]!.command.slice(1)}` : undefined}
          className="scroll-thin block w-full resize-none bg-transparent px-4 pb-1 pt-3 text-[16px] leading-6 placeholder:text-faint focus:outline-none sm:text-[15px]"
          enterKeyHint={isTouchPrimary() ? 'enter' : 'send'}
        />
        <div className="flex items-center gap-1 px-2 pb-2">
          <div className="min-w-0 flex-1">{toolbar}</div>
          {running && (
            <button
              type="button"
              onClick={onStop}
              aria-label="Stop"
              title="Stop"
              className="flex h-11 w-11 shrink-0 items-center justify-center rounded-full border border-border text-fg hover:bg-raised"
            >
              <Square className="h-3.5 w-3.5 fill-current" />
            </button>
          )}
          <button
            type="button"
            onClick={submit}
            disabled={!canSend}
            aria-label={running ? 'Steer' : 'Send'}
            title={running ? 'Steer' : 'Send'}
            className={clsx(
              'flex h-11 w-11 shrink-0 items-center justify-center rounded-full transition-colors',
              canSend ? 'bg-accent text-accent-fg hover:bg-accent/90' : 'bg-raised text-faint',
            )}
          >
            <ArrowUp className="h-5 w-5" />
          </button>
        </div>
      </div>
      {menuOpen && (
        <SlashMenu
          anchorRef={boxRef}
          matches={matches}
          selected={selected}
          onHover={setSelected}
          onPick={accept}
          onClose={() => setMenuDismissed(true)}
        />
      )}
    </div>
  );
}
