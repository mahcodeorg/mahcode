// Pure key-name / chord parsing for lib/keys.js ("Enter", "cmd+a",
// "shift+Tab", xdotool names such as "Return" / "Page_Down") → CDP
// Input.dispatchKeyEvent parameters. No chrome.* APIs (tested with node:test).

const NAMED = {
  enter: ["Enter", "Enter", 13, "\r"],
  return: ["Enter", "Enter", 13, "\r"],
  tab: ["Tab", "Tab", 9],
  escape: ["Escape", "Escape", 27],
  esc: ["Escape", "Escape", 27],
  backspace: ["Backspace", "Backspace", 8],
  delete: ["Delete", "Delete", 46],
  space: [" ", "Space", 32, " "],
  arrowup: ["ArrowUp", "ArrowUp", 38],
  up: ["ArrowUp", "ArrowUp", 38],
  arrowdown: ["ArrowDown", "ArrowDown", 40],
  down: ["ArrowDown", "ArrowDown", 40],
  arrowleft: ["ArrowLeft", "ArrowLeft", 37],
  left: ["ArrowLeft", "ArrowLeft", 37],
  arrowright: ["ArrowRight", "ArrowRight", 39],
  right: ["ArrowRight", "ArrowRight", 39],
  home: ["Home", "Home", 36],
  end: ["End", "End", 35],
  pageup: ["PageUp", "PageUp", 33],
  page_up: ["PageUp", "PageUp", 33],
  pagedown: ["PageDown", "PageDown", 34],
  page_down: ["PageDown", "PageDown", 34],
  insert: ["Insert", "Insert", 45],
};
for (let i = 1; i <= 12; i++) NAMED[`f${i}`] = [`F${i}`, `F${i}`, 111 + i];

const MODIFIER_NAMES = new Set(["ctrl", "control", "shift", "alt", "option", "cmd", "meta", "command", "super"]);

// CDP modifier bits: Alt=1, Ctrl=2, Meta/Command=4, Shift=8.
const MODIFIER_BITS = { alt: 1, ctrl: 2, control: 2, cmd: 4, meta: 4, command: 4, shift: 8 };

// macOS editing shortcuts are not run by synthetic key events; CDP needs the
// editor command spelled out.
const MAC_COMMANDS = { a: "selectAll", c: "copy", v: "paste", x: "cut", z: "undo" };

/** "cmd+shift" → CDP modifier bit mask. */
export function modifierMask(text) {
  if (!text) return 0;
  return text
    .toLowerCase()
    .split("+")
    .reduce((mask, part) => mask | (MODIFIER_BITS[part.trim()] || 0), 0);
}

/** One key name → {key, code, windowsVirtualKeyCode, text}; throws on unknown names. */
export function describeKey(name) {
  const lower = name.toLowerCase();
  if (NAMED[lower]) {
    const [key, code, keyCode, text] = NAMED[lower];
    return { key, code, windowsVirtualKeyCode: keyCode, text };
  }
  if (name.length === 1) {
    const upper = name.toUpperCase();
    const isLetter = /[a-z]/i.test(name);
    const isDigit = /[0-9]/.test(name);
    return {
      key: name,
      code: isLetter ? `Key${upper}` : isDigit ? `Digit${name}` : "",
      windowsVirtualKeyCode: isLetter || isDigit ? upper.charCodeAt(0) : name.charCodeAt(0),
      text: name,
    };
  }
  throw new Error(`Unknown key "${name}". Use names like Enter, Tab, Escape, ArrowDown, PageDown, F5 or single characters.`);
}

/** One chord ("cmd+shift+z", "Enter") → the keyDown event parameters. */
export function chordEvent(chord) {
  const parts = chord.split("+").map((p) => p.trim()).filter(Boolean);
  // A trailing "+" is the plus key itself ("+", "shift++").
  if (chord.trim().endsWith("+")) parts.push("+");
  const keyName = parts.filter((p) => !MODIFIER_NAMES.has(p.toLowerCase())).pop() || parts.pop();
  const modifierText = parts.filter((p) => MODIFIER_NAMES.has(p.toLowerCase())).join("+")
    .replace(/option/gi, "alt").replace(/super|command/gi, "cmd");
  const modifiers = modifierMask(modifierText);
  const info = describeKey(keyName);
  const commandKey = (modifiers & 4 || modifiers & 2) && info.key.length === 1 ? MAC_COMMANDS[info.key.toLowerCase()] : null;
  const commands = commandKey ? [modifiers & 8 && commandKey === "undo" ? "redo" : commandKey] : undefined;
  const text = modifiers & ~8 ? undefined : info.text && (modifiers & 8 ? info.text.toUpperCase() : info.text);
  return {
    type: text ? "keyDown" : "rawKeyDown",
    key: info.key,
    code: info.code,
    windowsVirtualKeyCode: info.windowsVirtualKeyCode,
    modifiers,
    text,
    unmodifiedText: text,
    commands,
  };
}

/** `text` is space-separated chords: "Backspace Backspace", "cmd+a Delete". */
export function splitChords(text) {
  const chords = text.trim().split(/\s+/).filter(Boolean);
  if (chords.some((c) => /^(cmd|ctrl|meta)\+(=|-|0|\+|plus|minus)$/i.test(c))) {
    throw new Error("Page zoom shortcuts are not supported; use the computer zoom action instead.");
  }
  return chords;
}
