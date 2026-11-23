import { test } from "node:test";
import assert from "node:assert/strict";
import { chordEvent, describeKey, modifierMask, splitChords } from "../extension/lib/keymap.js";

test("modifierMask: CDP bits", () => {
  assert.equal(modifierMask(""), 0);
  assert.equal(modifierMask(undefined), 0);
  assert.equal(modifierMask("alt"), 1);
  assert.equal(modifierMask("Ctrl+Shift"), 10);
  assert.equal(modifierMask("control"), 2);
  assert.equal(modifierMask("cmd+meta+command"), 4);
  assert.equal(modifierMask("alt + ctrl + cmd + shift"), 15);
  assert.equal(modifierMask("hyper"), 0);
});

test("describeKey: named keys and xdotool aliases", () => {
  assert.deepEqual(describeKey("Enter"), { key: "Enter", code: "Enter", windowsVirtualKeyCode: 13, text: "\r" });
  assert.deepEqual(describeKey("Return"), describeKey("enter"));
  assert.deepEqual(describeKey("Page_Down"), { key: "PageDown", code: "PageDown", windowsVirtualKeyCode: 34, text: undefined });
  assert.equal(describeKey("esc").key, "Escape");
  assert.equal(describeKey("Up").key, "ArrowUp");
  assert.equal(describeKey("space").text, " ");
  assert.equal(describeKey("F5").windowsVirtualKeyCode, 116);
  assert.equal(describeKey("f12").key, "F12");
});

test("describeKey: single characters", () => {
  assert.deepEqual(describeKey("a"), { key: "a", code: "KeyA", windowsVirtualKeyCode: 65, text: "a" });
  assert.deepEqual(describeKey("Z"), { key: "Z", code: "KeyZ", windowsVirtualKeyCode: 90, text: "Z" });
  assert.deepEqual(describeKey("5"), { key: "5", code: "Digit5", windowsVirtualKeyCode: 53, text: "5" });
  assert.deepEqual(describeKey("/"), { key: "/", code: "", windowsVirtualKeyCode: 47, text: "/" });
});

test("describeKey: unknown names throw a helpful error", () => {
  assert.throws(() => describeKey("Hyper"), /Unknown key "Hyper"/);
  assert.throws(() => describeKey("F13"), /Unknown key/);
});

test("chordEvent: plain keys type text", () => {
  assert.deepEqual(chordEvent("Enter"), {
    type: "keyDown", key: "Enter", code: "Enter", windowsVirtualKeyCode: 13, modifiers: 0, text: "\r", unmodifiedText: "\r", commands: undefined,
  });
  const tab = chordEvent("Tab");
  assert.equal(tab.type, "rawKeyDown");
  assert.equal(tab.text, undefined);
});

test("chordEvent: shift uppercases, other modifiers drop text", () => {
  const shiftA = chordEvent("shift+a");
  assert.equal(shiftA.type, "keyDown");
  assert.equal(shiftA.modifiers, 8);
  assert.equal(shiftA.text, "A");
  const altX = chordEvent("option+x");
  assert.equal(altX.modifiers, 1);
  assert.equal(altX.text, undefined);
  assert.equal(altX.type, "rawKeyDown");
  assert.equal(altX.commands, undefined);
  const shiftTab = chordEvent("shift+Tab");
  assert.equal(shiftTab.modifiers, 8);
  assert.equal(shiftTab.type, "rawKeyDown");
});

test("chordEvent: editor commands for cmd/ctrl shortcuts", () => {
  assert.deepEqual(chordEvent("cmd+a").commands, ["selectAll"]);
  assert.equal(chordEvent("cmd+a").modifiers, 4);
  assert.deepEqual(chordEvent("ctrl+c").commands, ["copy"]);
  assert.deepEqual(chordEvent("super+v").commands, ["paste"]);
  assert.deepEqual(chordEvent("Command+X").commands, ["cut"]);
  assert.deepEqual(chordEvent("cmd+z").commands, ["undo"]);
  assert.deepEqual(chordEvent("cmd+shift+z").commands, ["redo"]);
  assert.equal(chordEvent("cmd+shift+z").modifiers, 12);
  assert.equal(chordEvent("cmd+b").commands, undefined);
  assert.equal(chordEvent("cmd+Enter").commands, undefined);
});

test("chordEvent: spacing, case and the plus key", () => {
  assert.equal(chordEvent(" Ctrl + Shift + K ").modifiers, 10);
  assert.equal(chordEvent("CTRL+k").key, "k");
  assert.equal(chordEvent("+").key, "+");
  assert.equal(chordEvent("+").text, "+");
  const shiftPlus = chordEvent("shift++");
  assert.equal(shiftPlus.key, "+");
  assert.equal(shiftPlus.modifiers, 8);
  // A lone modifier is pressed as that key name -> unknown.
  assert.throws(() => chordEvent("ctrl"), /Unknown key "ctrl"/);
});

test("splitChords", () => {
  assert.deepEqual(splitChords("Backspace  Backspace"), ["Backspace", "Backspace"]);
  assert.deepEqual(splitChords("  cmd+a Delete\n"), ["cmd+a", "Delete"]);
  assert.deepEqual(splitChords("   "), []);
});

test("splitChords refuses page zoom shortcuts", () => {
  for (const zoom of ["cmd+=", "ctrl+-", "cmd+0", "Meta+plus", "ctrl+minus", "cmd++"]) {
    assert.throws(() => splitChords(`a ${zoom}`), /zoom/, zoom);
  }
  assert.deepEqual(splitChords("cmd+1 ctrl+shift+0"), ["cmd+1", "ctrl+shift+0"]);
});
