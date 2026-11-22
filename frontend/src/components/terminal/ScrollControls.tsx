import type { Terminal } from '@xterm/xterm';
import { ArrowDown, ChevronsDown, ChevronsUp } from 'lucide-react';
import { useEffect, useState } from 'react';
import { scrollPosition } from '../../lib/termTouch';

export interface PaneScrollState {
  atTop: boolean;
  atBottom: boolean;
  /** Output arrived while the user was scrolled up. */
  hasNewOutput: boolean;
}

const AT_REST: PaneScrollState = { atTop: true, atBottom: true, hasNewOutput: false };

/**
 * Follows the scrollback position of `term`. xterm keeps the viewport where
 * the user left it when output arrives while scrolled up (only user input
 * snaps to the bottom, via `scrollOnUserInput`), so new output just raises
 * `hasNewOutput` until the user returns to the bottom.
 */
export function usePaneScroll(term: Terminal | null, enabled: boolean): PaneScrollState {
  const [state, setState] = useState<PaneScrollState>(AT_REST);

  useEffect(() => {
    if (!term || !enabled) {
      setState(AT_REST);
      return;
    }
    const read = (wrote: boolean) => {
      const buf = term.buffer.active;
      const pos = scrollPosition(buf.viewportY, buf.baseY);
      setState((prev) => {
        const hasNewOutput = pos.atBottom ? false : prev.hasNewOutput || wrote;
        return prev.atTop === pos.atTop && prev.atBottom === pos.atBottom && prev.hasNewOutput === hasNewOutput
          ? prev
          : { ...pos, hasNewOutput };
      });
    };
    read(false);
    const subs = [
      term.onScroll(() => read(false)),
      term.onWriteParsed(() => read(true)),
      term.onResize(() => read(false)),
      term.buffer.onBufferChange(() => read(false)),
    ];
    return () => subs.forEach((s) => s.dispose());
  }, [term, enabled]);

  return state;
}

const BUTTON =
  'pointer-events-auto inline-flex h-11 w-11 items-center justify-center rounded-full border border-white/15 bg-black/70 text-white/90 shadow-lg backdrop-blur active:bg-white/20';

interface ScrollControlsProps extends PaneScrollState {
  onTop: () => void;
  onBottom: () => void;
}

/** Floating jump-to-top / jump-to-bottom buttons and the "new output" hint. */
export function ScrollControls({ atTop, atBottom, hasNewOutput, onTop, onBottom }: ScrollControlsProps) {
  if (atTop && atBottom) return null;
  // Cancelling pointerdown keeps focus (and the keyboard) on xterm's textarea.
  const keepFocus = (e: React.PointerEvent) => e.preventDefault();
  return (
    <div className="pointer-events-none absolute bottom-3 right-3 z-20 flex flex-col items-end gap-2">
      {!atTop && (
        <button type="button" aria-label="Scroll to top" onPointerDown={keepFocus} onClick={onTop} className={BUTTON}>
          <ChevronsUp className="h-5 w-5" />
        </button>
      )}
      {!atBottom && hasNewOutput && (
        <button
          type="button"
          onPointerDown={keepFocus}
          onClick={onBottom}
          className="pointer-events-auto inline-flex h-9 items-center gap-1 rounded-full bg-accent px-3 text-xs font-medium text-accent-fg shadow-lg"
        >
          New output
          <ArrowDown className="h-3.5 w-3.5" />
        </button>
      )}
      {!atBottom && (
        <button type="button" aria-label="Scroll to bottom" onPointerDown={keepFocus} onClick={onBottom} className={BUTTON}>
          <ChevronsDown className="h-5 w-5" />
        </button>
      )}
    </div>
  );
}
