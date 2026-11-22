import type { Terminal } from '@xterm/xterm';
import { keySequence, type ExtraKeyId, type Modifiers } from '../../lib/termKeys';
import { screenText } from '../../lib/termTouch';

/** Imperative actions the overlay toolbar / extra-keys bar run on the active pane. */
export interface TerminalHandle {
  /** Sends an extra-keys bar key, honoring the app's cursor-key mode. */
  pressKey: (id: ExtraKeyId, mods: Modifiers) => void;
  /** Pastes text (bracketed-paste aware, like a keyboard paste). */
  paste: (text: string) => void;
  /** The selection, or the visible screen when nothing is selected. */
  copyText: () => string;
  focus: () => void;
}

/** Builds the handle for a pane; `send` writes raw bytes to the PTY socket. */
export function createTerminalHandle(getTerm: () => Terminal | null, send: (data: string) => void): TerminalHandle {
  return {
    pressKey: (id, mods) => {
      const term = getTerm();
      const seq = keySequence(id, mods, term?.modes.applicationCursorKeysMode ?? false);
      if (!seq) return;
      send(seq);
      // Like typing, a key press returns the viewport to the prompt.
      term?.scrollToBottom();
      term?.focus();
    },
    paste: (text) => {
      const term = getTerm();
      if (!term || !text) return;
      term.paste(text);
      term.focus();
    },
    copyText: () => {
      const term = getTerm();
      if (!term) return '';
      if (term.hasSelection()) return term.getSelection();
      const buf = term.buffer.active;
      const lines: string[] = [];
      for (let y = buf.viewportY; y < buf.viewportY + term.rows; y++) {
        lines.push(buf.getLine(y)?.translateToString(true) ?? '');
      }
      return screenText(lines);
    },
    focus: () => getTerm()?.focus(),
  };
}
