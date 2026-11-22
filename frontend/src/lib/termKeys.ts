// Key mapping for the touch terminal's extra-keys bar and sticky modifiers.
//
// Phones have no Esc/Ctrl/Alt/arrow keys, so the terminal overlay docks a bar
// of them above the on-screen keyboard. Ctrl and Alt are *sticky*: tapping one
// arms it for the next key (typed on the keyboard or tapped on the bar), then
// it releases. Sequences follow xterm conventions so shells and TUIs agree.

export type ExtraKeyId =
  | 'esc' | 'tab' | 'ctrl' | 'alt'
  | 'left' | 'up' | 'down' | 'right'
  | 'pipe' | 'tilde' | 'slash' | 'dash'
  | 'home' | 'end' | 'pgup' | 'pgdn';

export interface ExtraKey {
  id: ExtraKeyId;
  label: string;
  /** Accessible name (the label is often a glyph). */
  aria: string;
  modifier?: boolean;
}

export const EXTRA_KEYS: readonly ExtraKey[] = [
  { id: 'esc', label: 'Esc', aria: 'Escape' },
  { id: 'tab', label: 'Tab', aria: 'Tab' },
  { id: 'ctrl', label: 'Ctrl', aria: 'Control (sticky)', modifier: true },
  { id: 'alt', label: 'Alt', aria: 'Alt (sticky)', modifier: true },
  { id: 'left', label: '←', aria: 'Left arrow' },
  { id: 'up', label: '↑', aria: 'Up arrow' },
  { id: 'down', label: '↓', aria: 'Down arrow' },
  { id: 'right', label: '→', aria: 'Right arrow' },
  { id: 'pipe', label: '|', aria: 'Pipe' },
  { id: 'tilde', label: '~', aria: 'Tilde' },
  { id: 'slash', label: '/', aria: 'Slash' },
  { id: 'dash', label: '-', aria: 'Dash' },
  { id: 'home', label: 'Home', aria: 'Home' },
  { id: 'end', label: 'End', aria: 'End' },
  { id: 'pgup', label: 'PgUp', aria: 'Page up' },
  { id: 'pgdn', label: 'PgDn', aria: 'Page down' },
];

export interface Modifiers {
  ctrl: boolean;
  alt: boolean;
}

export const NO_MODIFIERS: Modifiers = { ctrl: false, alt: false };

export function hasModifiers(mods: Modifiers): boolean {
  return mods.ctrl || mods.alt;
}

/** Ctrl+<char> as a C0 control code, or the char unchanged when it has none. */
export function ctrlChar(ch: string): string {
  if (ch.length !== 1) return ch;
  if (ch === ' ' || ch === '@') return '\x00';
  if (ch === '?') return '\x7f';
  if (ch === '/') return '\x1f';
  const code = ch.charCodeAt(0);
  if (code >= 97 && code <= 122) return String.fromCharCode(code - 96); // a-z
  if (code >= 65 && code <= 95) return String.fromCharCode(code - 64); // A-Z [ \ ] ^ _
  return ch;
}

/**
 * Applies sticky modifiers to text produced by the keyboard. Only a single
 * typed character is modified: multi-character input (autocorrect, paste,
 * terminal-generated sequences) passes through unchanged.
 */
export function applyModifiers(data: string, mods: Modifiers): string {
  if (!hasModifiers(mods) || Array.from(data).length !== 1) return data;
  const base = mods.ctrl ? ctrlChar(data) : data;
  return mods.alt ? `\x1b${base}` : base;
}

/** xterm modifier parameter: 1 + Shift(1) + Alt(2) + Ctrl(4). */
function modifierParam(mods: Modifiers): number {
  return 1 + (mods.alt ? 2 : 0) + (mods.ctrl ? 4 : 0);
}

const CURSOR_FINAL: Partial<Record<ExtraKeyId, string>> = {
  up: 'A', down: 'B', right: 'C', left: 'D', home: 'H', end: 'F',
};

const CHAR_KEYS: Partial<Record<ExtraKeyId, string>> = {
  pipe: '|', tilde: '~', slash: '/', dash: '-',
};

/**
 * Byte sequence for an extra-keys bar key. `appCursor` is DECCKM (the
 * application cursor keys mode vim/less enable), which switches unmodified
 * arrows/Home/End from `CSI x` to `SS3 x`. Modifier keys return ''.
 */
export function keySequence(id: ExtraKeyId, mods: Modifiers = NO_MODIFIERS, appCursor = false): string {
  const final = CURSOR_FINAL[id];
  if (final) {
    const m = modifierParam(mods);
    if (m > 1) return `\x1b[1;${m}${final}`;
    return appCursor ? `\x1bO${final}` : `\x1b[${final}`;
  }
  if (id === 'pgup' || id === 'pgdn') {
    const n = id === 'pgup' ? 5 : 6;
    const m = modifierParam(mods);
    return m > 1 ? `\x1b[${n};${m}~` : `\x1b[${n}~`;
  }
  if (id === 'esc') return mods.alt ? '\x1b\x1b' : '\x1b';
  if (id === 'tab') return mods.alt ? '\x1b\t' : '\t';
  const ch = CHAR_KEYS[id];
  return ch ? applyModifiers(ch, mods) : '';
}
