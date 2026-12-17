import { clsx } from 'clsx';
import { ArrowUp, Plus, Square, X } from 'lucide-react';
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import { acceptOnEnter, filterCommands, resolveSelection, suggestionQuery, type CommandSuggestion, type SlashSelection } from '../../lib/commands';
import type { Attachment } from '../../lib/attachments';
import { formatTokens } from '../../lib/format';
import type { MentionItem } from '../../lib/mentions';
import { Spinner } from '../ui/primitives';
import { AttachmentStrip } from './Attachments';
import { MentionMenu, mentionOptionId } from './MentionMenu';
import {
  loadDraft,
  loadPromptHistory,
  pushPromptHistory,
  saveDraft,
  stepHistoryDown,
  stepHistoryUp,
  type HistoryNavState,
} from './promptHistory';
import { SlashMenu } from './SlashMenu';
import { useComposerAttachments } from './useComposerAttachments';
import { useMentionMenu } from './useMentionMenu';
import { useAppSettings } from '../../store/appSettings';

const MAX_HEIGHT_PX = 240;
const TOKENS_PER_IMAGE = 850;

/** Heuristic token count for the unsent draft (~4 chars/token + ~850 tokens/image). */
export function estimateDraftTokens(text: string, imageCount: number): number {
  const trimmed = text.trim();
  const textTokens = trimmed.length > 0 ? Math.ceil(trimmed.length / 4) : 0;
  return textTokens + Math.max(0, imageCount) * TOKENS_PER_IMAGE;
}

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
  loadMentions,
  clearSeq = 0,
}: {
  running: boolean;
  disabled?: boolean;
  placeholder?: string;
  /** Returns false when the message could not be delivered (text and images are kept). */
  onSend: (text: string, attachments: Attachment[]) => boolean | Promise<boolean>;
  onStop: () => void;
  toolbar?: ReactNode;
  /** sessionStorage key for preserving an unsent draft per session. */
  draftKey: string;
  /** Runs a slash command; returns true when `content` was a command (it is then not sent). */
  onCommand?: (content: string) => boolean;
  /** Loads the `@` catalog (skills, agents) for this session's project. */
  loadMentions?: () => Promise<MentionItem[]>;
  /** Incrementing this clears the composer draft and attachments externally. */
  clearSeq?: number;
}) {
  const [text, setText] = useState(() => loadDraft(draftKey));
  const historyKey = draftKey.includes('.draft.') ? draftKey.replace('.draft.', '.history.') : `${draftKey}.history`;
  const [history, setHistory] = useState<string[]>(() => loadPromptHistory(historyKey));
  const [historyNav, setHistoryNav] = useState<HistoryNavState>({ index: null, draft: '' });
  const ref = useRef<HTMLTextAreaElement>(null);
  const fileRef = useRef<HTMLInputElement>(null);
  const { sendOnEnter } = useAppSettings();
  const images = useComposerAttachments(!disabled);
  const [sending, setSending] = useState(false);
  const boxRef = useRef<HTMLDivElement>(null);
  // Selection is keyed by the query it was made for, so a new query always
  // starts at the top match — no effect race where Enter runs a stale row.
  const [selection, setSelection] = useState<SlashSelection>({ query: null, index: 0 });
  const [menuDismissed, setMenuDismissed] = useState(false);
  const query = onCommand ? suggestionQuery(text) : null;
  const matches = useMemo(() => (query === null ? [] : filterCommands(query)), [query]);
  const menuOpen = query !== null && !menuDismissed && !disabled;
  const [caret, setCaret] = useState(() => text.length);
  const mentions = useMentionMenu({
    text,
    caret,
    enabled: !disabled && !menuOpen,
    load: loadMentions,
    onApply: (value, cursor) => setBuffer(value, cursor),
  });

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
    saveDraft(draftKey, text);
  }, [text, draftKey]);

  const prevClearSeqRef = useRef(clearSeq);
  useEffect(() => {
    if (clearSeq !== prevClearSeqRef.current) {
      prevClearSeqRef.current = clearSeq;
      setText('');
      images.clear();
    }
  }, [clearSeq, images]);

  const submit = () => {
    const content = text.trim();
    const attached = images.attachments;
    if ((!content && attached.length === 0) || disabled || sending || images.preparing) return;
    if (content) setHistory(pushPromptHistory(historyKey, content));
    setHistoryNav({ index: null, draft: '' });
    if (attached.length === 0 && onCommand?.(content)) {
      setText('');
      return;
    }
    const done = (ok: boolean) => {
      if (!ok) return;
      setText('');
      images.clear();
    };
    const result = onSend(content, attached);
    if (typeof result === 'boolean') {
      done(result);
      return;
    }
    setSending(true);
    void result.then(done, () => undefined).finally(() => setSending(false));
  };

  const setBuffer = (value: string, cursor = value.length) => {
    setText(value);
    setCaret(cursor);
    requestAnimationFrame(() => {
      const el = ref.current;
      if (!el) return;
      el.focus();
      el.setSelectionRange(cursor, cursor);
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

  const hasContent = text.trim().length > 0 || images.attachments.length > 0;
  const canSend = hasContent && !disabled && !sending && !images.preparing;
  const estimatedTokens = hasContent ? estimateDraftTokens(text, images.attachments.length) : 0;
  const estimateTitle =
    images.attachments.length > 0
      ? `Estimated draft size: ~${estimatedTokens.toLocaleString()} tokens (${images.attachments.length} image${images.attachments.length === 1 ? '' : 's'} × ~${TOKENS_PER_IMAGE} tok)`
      : `Estimated draft size: ~${estimatedTokens.toLocaleString()} tokens`;

  return (
    <div className="pb-safe shrink-0 bg-gradient-to-t from-bg via-bg to-bg/0 px-4 pt-2 sm:px-8">
      <div
        ref={boxRef}
        className={clsx(
          'composer-box mx-auto mb-3 w-full max-w-3xl rounded-2xl border bg-surface shadow-sm transition-colors',
          disabled
            ? 'cursor-not-allowed border-border bg-raised/40 opacity-60'
            : images.dragging
              ? 'border-dashed border-accent bg-accent/5'
              : 'border-border focus-within:border-accent/60',
        )}
      >
        <AttachmentStrip
          attachments={images.attachments}
          preparing={images.preparing}
          preparingCount={images.preparingCount}
          onRemove={images.remove}
        />
        {images.errors.length > 0 && (
          <div role="alert" className="mx-3 mt-2 flex items-start gap-2 rounded-lg border border-danger/30 bg-danger/5 px-2.5 py-1.5 text-xs text-danger">
            <ul className="min-w-0 flex-1 space-y-0.5">
              {images.errors.map((error) => (
                <li key={error} className="break-words">
                  {error}
                </li>
              ))}
            </ul>
            <button type="button" onClick={images.dismissErrors} aria-label="Dismiss" className="shrink-0 text-danger/80 hover:text-danger">
              <X className="h-3.5 w-3.5" />
            </button>
          </div>
        )}
        <textarea
          ref={ref}
          value={text}
          disabled={disabled}
          onChange={(e) => {
            setText(e.target.value);
            setCaret(e.target.selectionStart ?? e.target.value.length);
            if (historyNav.index !== null) setHistoryNav({ index: null, draft: '' });
          }}
          onSelect={(e) => setCaret(e.currentTarget.selectionStart ?? 0)}
          onPaste={images.onPaste}
          onKeyDown={(e) => {
            if (onMenuKey(e) || mentions.onKey(e)) {
              e.preventDefault();
              e.stopPropagation();
              return;
            }
            if (e.key === 'ArrowUp' && !e.shiftKey && !e.metaKey && !e.ctrlKey && !e.altKey) {
              const atStart = e.currentTarget.selectionStart === 0 && e.currentTarget.selectionEnd === 0;
              if (text === '' || atStart || historyNav.index !== null) {
                const stepped = stepHistoryUp(history, historyNav, text);
                if (stepped) {
                  e.preventDefault();
                  setHistoryNav(stepped.nextNav);
                  setBuffer(stepped.nextText);
                  return;
                }
              }
            }
            if (e.key === 'ArrowDown' && !e.shiftKey && !e.metaKey && !e.ctrlKey && !e.altKey && historyNav.index !== null) {
              const stepped = stepHistoryDown(history, historyNav);
              if (stepped) {
                e.preventDefault();
                setHistoryNav(stepped.nextNav);
                setBuffer(stepped.nextText);
                return;
              }
            }
            if (e.key === 'Enter' && !e.nativeEvent.isComposing && !isTouchPrimary()) {
              const shouldSend = sendOnEnter ? !e.shiftKey : e.metaKey || e.ctrlKey;
              if (shouldSend) {
                e.preventDefault();
                submit();
              }
            }
          }}
          rows={1}
          placeholder={placeholder ?? (running ? 'Steer the current turn…' : 'Message mahcode…')}
          aria-label="Message"
          role="combobox"
          aria-expanded={menuOpen || mentions.open}
          aria-controls={menuOpen ? 'slash-menu' : mentions.open ? 'mention-menu' : undefined}
          aria-autocomplete="list"
          aria-activedescendant={
            menuOpen && matches[selected]
              ? `slash-${matches[selected]!.command.slice(1)}`
              : mentions.open && mentions.matches[mentions.selected]
                ? mentionOptionId(mentions.matches[mentions.selected]!)
                : undefined
          }
          className="scroll-thin block w-full resize-none bg-transparent px-4 pb-1 pt-3 text-[16px] leading-6 placeholder:text-faint focus:outline-none disabled:cursor-not-allowed sm:text-[15px]"
          enterKeyHint={isTouchPrimary() ? 'enter' : 'send'}
        />
        <div className="flex items-center gap-1 px-2 pb-2">
          <button
            type="button"
            onClick={() => fileRef.current?.click()}
            disabled={disabled}
            aria-label="Attach images"
            title="Attach images"
            className="flex h-9 w-9 shrink-0 items-center justify-center rounded-full text-muted transition-colors hover:bg-raised hover:text-fg disabled:opacity-40"
          >
            <Plus className="h-5 w-5" />
          </button>
          <input
            ref={fileRef}
            type="file"
            accept="image/*"
            multiple
            hidden
            onChange={(e) => {
              const files = Array.from(e.target.files ?? []);
              e.target.value = '';
              images.add(files);
            }}
          />
          <div className="min-w-0 flex-1">{toolbar}</div>
          {hasContent && (
            <span
              data-testid="draft-token-estimate"
              title={estimateTitle}
              aria-label={`Estimated ${estimatedTokens} tokens`}
              className="shrink-0 select-none px-1.5 text-[11px] tabular-nums text-faint"
            >
              ~{formatTokens(estimatedTokens)} tok
            </span>
          )}
          {running && (
            <button
              type="button"
              onClick={onStop}
              disabled={disabled}
              aria-label="Stop"
              title="Stop"
              className="flex h-11 w-11 shrink-0 items-center justify-center rounded-full border border-border text-fg hover:bg-raised disabled:cursor-not-allowed disabled:opacity-40"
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
            {sending ? <Spinner className="h-5 w-5" /> : <ArrowUp className="h-5 w-5" />}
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
      {mentions.open && (
        <MentionMenu
          anchorRef={boxRef}
          catalog={mentions.catalog}
          matches={mentions.matches}
          selected={mentions.selected}
          onHover={mentions.setSelected}
          onPick={mentions.pick}
          onClose={mentions.dismiss}
        />
      )}
    </div>
  );
}
