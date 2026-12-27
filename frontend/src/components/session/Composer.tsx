import { clsx } from 'clsx';
import { ArrowUp, Camera, Images, Mic, Paperclip, MoreHorizontal, Plus, Square, X } from 'lucide-react';
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import { acceptOnEnter, filterCommands, resolveSelection, suggestionQuery, type CommandSuggestion, type SlashSelection } from '../../lib/commands';
import type { FileMatch } from '../../api/files';
import type { Attachment } from '../../lib/attachments';
import { formatTokens } from '../../lib/format';
import type { MentionItem } from '../../lib/mentions';
import { Menu, MenuItem } from '../ui/Menu';
import { Popover } from '../ui/Popover';
import { toast } from '../ui/Toast';
import { spliceDictation, useDictation } from '../../session/useDictation';
import { DictationOverlay } from './DictationOverlay';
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
import { QueuedMessages, type QueuedMessageItem } from './QueuedMessages';
import { SlashMenu } from './SlashMenu';
import { useComposerAttachments } from './useComposerAttachments';
import { useMentionMenu } from './useMentionMenu';
import { useAppSettings } from '../../store/appSettings';

const MIN_HEIGHT_PX = 48;
const MAX_HEIGHT_PX = 288; // 12 lines * 24px (leading-6)
const OVERFLOW_WIDTH_PX = 460;
const TOKENS_PER_IMAGE = 850;

export function isCompactToolbar(width: number): boolean {
  return width > 0 && width < OVERFLOW_WIDTH_PX;
}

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
  onQueue,
  onSteer,
  onStop,
  toolbar,
  permissionPicker,
  lowPriorityToolbar,
  rightToolbar,
  leftToolbar,
  defaultCompactToolbar = false,
  queuedMessages = [],
  onSteerQueued,
  onEditQueued,
  onRemoveQueued,
  draftKey,
  onCommand,
  loadMentions,
  searchFiles,
  clearSeq = 0,
  insert = null,
  sendLabel,
}: {
  running: boolean;
  disabled?: boolean;
  placeholder?: string;
  /** Returns false when the message could not be delivered (text and images are kept). */
  onSend: (text: string, attachments: Attachment[]) => boolean | Promise<boolean>;
  /** Optional queue handler when running + Enter (falls back to `onSend`). */
  onQueue?: (text: string, attachments: Attachment[]) => boolean | Promise<boolean>;
  /** Optional direct-steer handler when running + ⌘Enter (falls back to `onSend`). */
  onSteer?: (text: string, attachments: Attachment[]) => boolean | Promise<boolean>;
  onStop: () => void;
  toolbar?: ReactNode;
  permissionPicker?: ReactNode;
  /** Low-priority controls (e.g. BranchPicker, ReasoningPicker) moved into `…` on narrow panes. */
  lowPriorityToolbar?: ReactNode;
  rightToolbar?: ReactNode;
  /** Primary controls right after the attach button (the model picker with its effort). */
  leftToolbar?: ReactNode;
  defaultCompactToolbar?: boolean;
  queuedMessages?: QueuedMessageItem[];
  onSteerQueued?: (key: string) => void;
  onEditQueued?: (key: string, text: string) => void;
  onRemoveQueued?: (key: string) => void;
  /** sessionStorage key for preserving an unsent draft per session. */
  draftKey: string;
  /** Runs a slash command; returns true when `content` was a command (it is then not sent). */
  onCommand?: (content: string) => boolean;
  /** Loads the `@` catalog (skills, agents) for this session's project. */
  loadMentions?: () => Promise<MentionItem[]>;
  /** Searches workspace files for `@` path mentions. */
  searchFiles?: (q: string) => Promise<FileMatch[]>;
  /** Incrementing this clears the composer draft and attachments externally. */
  clearSeq?: number;
  /** Text to add to the draft, once per `seq` (a waiting message being edited). */
  insert?: { seq: number; text: string } | null;
  /** Name of the send button while running, when it does not steer. */
  sendLabel?: string;
}) {
  const [text, setText] = useState(() => loadDraft(draftKey));
  const historyKey = draftKey.includes('.draft.') ? draftKey.replace('.draft.', '.history.') : `${draftKey}.history`;
  const [history, setHistory] = useState<string[]>(() => loadPromptHistory(historyKey));
  const [historyNav, setHistoryNav] = useState<HistoryNavState>({ index: null, draft: '' });
  const ref = useRef<HTMLTextAreaElement>(null);
  const fileRef = useRef<HTMLInputElement>(null);
  const photoRef = useRef<HTMLInputElement>(null);
  const cameraRef = useRef<HTMLInputElement>(null);
  const attachRef = useRef<HTMLButtonElement>(null);
  const [attachMenuOpen, setAttachMenuOpen] = useState(false);
  const dictation = useDictation();
  useEffect(() => {
    if (dictation.error) toast(dictation.error, 'error');
  }, [dictation.error]);
  // Where the dictation goes: the draft and caret when the mic was pressed.
  const dictationBaseRef = useRef<{ text: string; at: number } | null>(null);
  const { sendOnEnter } = useAppSettings();
  const images = useComposerAttachments(!disabled);
  const [sending, setSending] = useState(false);
  const lastMode = useRef<'send' | 'queue' | 'steer'>('send');
  const boxRef = useRef<HTMLDivElement>(null);
  const toolbarRowRef = useRef<HTMLDivElement>(null);
  const overflowBtnRef = useRef<HTMLButtonElement>(null);
  const [compactToolbar, setCompactToolbar] = useState(defaultCompactToolbar);
  const [overflowOpen, setOverflowOpen] = useState(false);
  // Selection is keyed by the query it was made for, so a new query always
  // starts at the top match — no effect race where Enter runs a stale row.
  const [selection, setSelection] = useState<SlashSelection>({ query: null, index: 0 });
  const [menuDismissed, setMenuDismissed] = useState(false);
  const query = onCommand ? suggestionQuery(text) : null;
  const matches = useMemo(() => (query === null ? [] : filterCommands(query)), [query]);
  const menuOpen = query !== null && !menuDismissed && !disabled;
  const [caret, setCaret] = useState(() => text.length);
  const startDictation = () => {
    const base = { text, at: caret };
    dictationBaseRef.current = base;
    ref.current?.blur();
    dictation.start((transcript) => {
      const next = spliceDictation(base.text, base.at, transcript);
      setText(next.text);
      setCaret(next.caret);
    });
  };
  const cancelDictation = () => {
    dictation.cancel();
    const base = dictationBaseRef.current;
    if (base) {
      setText(base.text);
      setCaret(base.at);
    }
  };
  const mentions = useMentionMenu({
    text,
    caret,
    enabled: !disabled && !menuOpen,
    load: loadMentions,
    searchFiles,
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
    el.style.height = `${Math.max(MIN_HEIGHT_PX, Math.min(el.scrollHeight, MAX_HEIGHT_PX))}px`;
  }, [text]);

  useEffect(() => {
    const el = toolbarRowRef.current;
    if (!el || typeof ResizeObserver === 'undefined') return;
    const update = (width: number) => {
      if (width > 0) setCompactToolbar(isCompactToolbar(width));
    };
    const observer = new ResizeObserver((entries) => {
      const width = entries[0]?.contentRect.width ?? el.clientWidth;
      update(width);
    });
    observer.observe(el);
    update(el.clientWidth);
    return () => observer.disconnect();
  }, []);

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

  const submit = (mode: 'send' | 'queue' | 'steer' = 'send') => {
    const content = text.trim();
    const attached = images.attachments;
    if ((!content && attached.length === 0) || disabled || sending || images.preparing) return;
    lastMode.current = mode;
    if (content && content !== history[history.length - 1]) setHistory(pushPromptHistory(historyKey, content));
    setHistoryNav({ index: null, draft: '' });
    if (attached.length === 0 && onCommand?.(content)) {
      setText('');
      return;
    }
    const done = (ok: boolean) => {
      if (!ok) return;
      // Sending a first message replaces this composer before it can save the
      // emptied box, so the stored copy goes here.
      if (loadDraft(draftKey).trim() === content) saveDraft(draftKey, '');
      // Typed or attached while the files went up: it stays.
      setText((current) => (current.trim() === content ? '' : current));
      images.clear(attached);
    };
    const handler =
      mode === 'steer'
        ? (onSteer ?? onSend)
        : mode === 'queue'
          ? (onQueue ?? onSend)
          : onSend;
    const result = handler(content, attached);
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

  const insertedRef = useRef(insert?.seq);
  useEffect(() => {
    if (!insert || insert.seq === insertedRef.current) return;
    insertedRef.current = insert.seq;
    setBuffer(text.trim() ? `${text}\n${insert.text}` : insert.text);
  });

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
  const pictures = images.attachments.filter((a) => a.dataUrl).length;
  const estimatedTokens = hasContent ? estimateDraftTokens(text, pictures) : 0;
  const estimateTitle =
    pictures > 0
      ? `Estimated draft size: ~${estimatedTokens.toLocaleString()} tokens (${pictures} image${pictures === 1 ? '' : 's'} × ~${TOKENS_PER_IMAGE} tok)`
      : `Estimated draft size: ~${estimatedTokens.toLocaleString()} tokens`;

  const showStopPrimary = running && !hasContent;

  const handleEditQueued = (key: string, queuedText: string) => {
    onEditQueued?.(key, queuedText);
    setBuffer(queuedText);
  };

  return (
    <div className="composer-dock pb-safe shrink-0 bg-transparent px-4 pt-2 sm:px-8" data-no-drawer-swipe>
      <QueuedMessages
        items={queuedMessages}
        onSteer={onSteerQueued}
        onEdit={onEditQueued || onRemoveQueued ? handleEditQueued : undefined}
        onRemove={onRemoveQueued}
        disabled={disabled}
      />
      {dictation.listening && (
        <DictationOverlay
          transcript={dictation.transcript}
          hearing={dictation.hearing}
          startedAt={dictation.startedAt}
          onStop={dictation.stop}
          onCancel={cancelDictation}
        />
      )}
      <div
        ref={boxRef}
        className={clsx(
          dictation.listening && 'hidden',
          'composer-box relative mx-auto mb-3 w-full max-w-[46rem] rounded-xl border bg-chat-composer-surface p-1.5 transition-colors',
          disabled
            ? 'cursor-not-allowed border-border/60 opacity-60'
            : images.dragging
              ? 'border-dashed border-accent bg-accent/5'
              : running
                ? 'composer-running focus-within:border-accent/70'
                : 'border-chat-composer-border focus-within:border-accent/60',
        )}
      >
        {images.dragging && !disabled && (
          <div className="pointer-events-none absolute inset-0 z-10 flex items-center justify-center rounded-xl bg-chat-composer-surface text-sm font-medium text-accent">
            Drop files to attach
          </div>
        )}
        <AttachmentStrip
          attachments={images.attachments}
          preparing={images.preparing}
          preparingCount={images.preparingCount}
          onRemove={images.remove}
          onRetry={sending ? undefined : () => submit(lastMode.current)}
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
              if (running) {
                if (e.metaKey || e.ctrlKey) {
                  e.preventDefault();
                  submit('steer');
                  return;
                }
                if (sendOnEnter && !e.shiftKey) {
                  e.preventDefault();
                  submit('queue');
                  return;
                }
              } else {
                const shouldSend = sendOnEnter ? !e.shiftKey : e.metaKey || e.ctrlKey;
                if (shouldSend) {
                  e.preventDefault();
                  submit('send');
                }
              }
            }
          }}
          rows={1}
          placeholder={placeholder ?? 'Ask anything, @ to mention files, / for commands'}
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
          className="scroll-thin block min-h-[48px] w-full resize-none bg-transparent px-3 pb-1 pt-2 text-[16px] leading-6 placeholder:text-faint focus:outline-none disabled:cursor-not-allowed sm:text-[15px]"
          enterKeyHint={isTouchPrimary() ? 'enter' : 'send'}
        />
        <div ref={toolbarRowRef} data-testid="composer-toolbar" className="flex items-center gap-1 px-1 pb-1">
          <button
            ref={attachRef}
            type="button"
            // Phones get a choice so the camera opens straight away; desktops go to the file picker.
            onClick={() => (isTouchPrimary() ? setAttachMenuOpen((v) => !v) : fileRef.current?.click())}
            disabled={disabled}
            aria-label="Attach files"
            aria-haspopup={isTouchPrimary() ? 'menu' : undefined}
            title="Attach files"
            className="flex h-8 w-8 shrink-0 items-center justify-center rounded-full text-muted transition-colors hover:bg-fg/[0.07] hover:text-fg disabled:cursor-not-allowed disabled:opacity-40 touch:h-11 touch:w-11"
          >
            <Plus className="h-4 w-4" />
          </button>
          <input
            ref={fileRef}
            type="file"
            multiple
            hidden
            data-testid="file-input"
            onChange={(e) => {
              const files = Array.from(e.target.files ?? []);
              e.target.value = '';
              images.add(files);
            }}
          />
          <input
            ref={photoRef}
            type="file"
            accept="image/*"
            multiple
            hidden
            data-testid="photo-input"
            onChange={(e) => {
              const files = Array.from(e.target.files ?? []);
              e.target.value = '';
              images.add(files);
            }}
          />
          <input
            ref={cameraRef}
            type="file"
            accept="image/*"
            capture="environment"
            hidden
            data-testid="camera-input"
            onChange={(e) => {
              const files = Array.from(e.target.files ?? []);
              e.target.value = '';
              images.add(files);
            }}
          />
          {attachMenuOpen && (
            <Menu anchorRef={attachRef} onClose={() => setAttachMenuOpen(false)} label="Attach" align="start" width={200}>
              <MenuItem
                icon={<Camera className="h-4 w-4" />}
                onSelect={() => {
                  setAttachMenuOpen(false);
                  cameraRef.current?.click();
                }}
              >
                Take photo
              </MenuItem>
              <MenuItem
                icon={<Images className="h-4 w-4" />}
                onSelect={() => {
                  setAttachMenuOpen(false);
                  photoRef.current?.click();
                }}
              >
                Photos
              </MenuItem>
              <MenuItem
                icon={<Paperclip className="h-4 w-4" />}
                onSelect={() => {
                  setAttachMenuOpen(false);
                  fileRef.current?.click();
                }}
              >
                Files
              </MenuItem>
            </Menu>
          )}
          {leftToolbar}
          {permissionPicker}
          {!compactToolbar && lowPriorityToolbar}
          {compactToolbar && lowPriorityToolbar && (
            <>
              <button
                ref={overflowBtnRef}
                type="button"
                disabled={disabled}
                onClick={() => setOverflowOpen((v) => !v)}
                aria-label="More options"
                aria-expanded={overflowOpen}
                title="More options"
                className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg text-muted transition-colors hover:bg-fg/[0.07] hover:text-fg disabled:cursor-not-allowed disabled:opacity-40"
              >
                <MoreHorizontal className="h-4 w-4" aria-hidden />
              </button>
              {overflowOpen && (
                <Popover
                  anchorRef={overflowBtnRef}
                  onClose={() => setOverflowOpen(false)}
                  side="up"
                  align="start"
                  width={260}
                  maxHeight={320}
                  label="More options"
                >
                  <div className="flex flex-wrap items-center gap-1.5 p-2">{lowPriorityToolbar}</div>
                </Popover>
              )}
            </>
          )}
          <div className="min-w-0 flex-1">{toolbar}</div>
          {rightToolbar}
          {dictation.supported && (
            <button
              type="button"
              disabled={disabled}
              onClick={startDictation}
              aria-label="Dictate"
              title="Dictate"
              className="flex h-8 w-8 shrink-0 items-center justify-center rounded-full text-muted transition-colors hover:bg-fg/[0.07] hover:text-fg disabled:cursor-not-allowed disabled:opacity-40"
            >
              <Mic className="h-4 w-4" />
            </button>
          )}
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
          {showStopPrimary ? (
            <button
              type="button"
              onClick={onStop}
              disabled={disabled}
              aria-label="Stop"
              title="Stop"
              className="flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-fg text-bg transition-colors hover:opacity-90 disabled:cursor-not-allowed disabled:opacity-40"
            >
              <Square className="h-3.5 w-3.5 fill-current" />
            </button>
          ) : (
            <button
              type="button"
              onClick={() => submit(running ? 'steer' : 'send')}
              disabled={!canSend}
              aria-label={sendLabel ?? (running ? 'Steer' : 'Send')}
              title={sendLabel ?? (running ? 'Steer' : 'Send')}
              className={clsx(
                'flex h-8 w-8 shrink-0 items-center justify-center rounded-full transition-colors',
                canSend ? 'bg-accent text-accent-fg hover:bg-accent/90' : 'bg-raised text-faint',
              )}
            >
              {sending ? <Spinner className="h-4 w-4" /> : <ArrowUp className="h-4 w-4" />}
            </button>
          )}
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
