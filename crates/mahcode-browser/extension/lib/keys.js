// Key presses through CDP Input.dispatchKeyEvent. Chord parsing lives in
// keymap.js (pure, tested with node:test).

import { cdp } from "./cdp.js";
import { chordEvent, splitChords } from "./keymap.js";

/** Press one chord, e.g. "cmd+shift+z" or "Enter". */
export async function pressChord(tabId, chord) {
  const down = chordEvent(chord);
  await cdp(tabId, "Input.dispatchKeyEvent", down);
  await cdp(tabId, "Input.dispatchKeyEvent", {
    type: "keyUp",
    key: down.key,
    code: down.code,
    windowsVirtualKeyCode: down.windowsVirtualKeyCode,
    modifiers: down.modifiers,
  });
}

/** `text` is space-separated chords: "Backspace Backspace", "cmd+a Delete". */
export async function pressKeys(tabId, text, repeat = 1) {
  const chords = splitChords(text);
  for (let r = 0; r < Math.max(1, Math.min(100, repeat)); r++) {
    for (const chord of chords) await pressChord(tabId, chord);
  }
}
