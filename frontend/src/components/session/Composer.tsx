import { clsx } from 'clsx';
import { ArrowUp, Square } from 'lucide-react';
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react';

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
}) {
  const [text, setText] = useState(() => {
    try {
      return sessionStorage.getItem(draftKey) ?? '';
    } catch {
      return '';
    }
  });
  const ref = useRef<HTMLTextAreaElement>(null);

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
    if (onSend(content)) setText('');
  };

  const canSend = text.trim().length > 0 && !disabled;

  return (
    <div className="pb-safe shrink-0 bg-gradient-to-t from-bg via-bg to-bg/0 px-3 pt-2 sm:px-6">
      <div className="mx-auto mb-3 w-full max-w-3xl rounded-2xl border border-border bg-surface shadow-sm focus-within:border-accent/60">
        <textarea
          ref={ref}
          value={text}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing && !isTouchPrimary()) {
              e.preventDefault();
              submit();
            }
          }}
          rows={1}
          placeholder={placeholder ?? (running ? 'Steer the current turn…' : 'Message mahcode…')}
          aria-label="Message"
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
    </div>
  );
}
