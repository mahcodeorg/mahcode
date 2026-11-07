# BACKLOG

Bugs and issues found in the `mahcode` harness. Newest entries should be appended to the bottom with a sequential ID, date, and reproduction notes.

---

## BUG-001 — Pasted image not recognized when embedded in the middle of text

**Status:** Fixed (2026-11-07)
**Reported:** 2026-11-
**Severity:** Medium

### Description
When pasting content containing an image, the harness sometimes fails to recognize the pasted image as an image — specifically when it is inserted **without a surrounding space**, i.e. directly adjacent to other text.

### Root cause / fix direction
After inserting a badge in the composer, immediately-following text ends up glued to it, e.g.:

```
[path/to/image.png]text right after it
```

The parser then treats `[path/to/image.png]text` as one unbroken token and fails to detect the image. **Solution: whenever a badge is created/inserted in the composer, always include a trailing space after it** (and pad a leading space if needed), so the badge is always a standalone token.

### Example
Pasted path: `/Users/nc/.mothership/drops/Screenshot 2026-11-07 at 11.46.16.png`

Observed behavior: the pasted image reference is not detected as an image (it appears only as inline text), rather than being detached/rendered as an image attachment card.

### Expected behavior
- Badge insertion in the composer should always include a trailing space (and leading space when adjacent to text), so the badge is always a standalone token.
- Any pasted file path referencing an image (`.png`, `.jpg`, etc.) should be detected regardless of its position in the text (start, middle, or end) and regardless of whether spaces separate it from surrounding text.
- It should be converted into an image attachment rendered as a card in the TUI (not lose styling) and sent to the LLM as an image content part when supported by the model.

### Repro notes
- Copy a screenshot or file path.
- Paste it into the composer **directly adjacent to text with no space** (this is the default badge-insertion position).
- Submit — image detection misses the path; no attachment card is created.

---

## BUG-002 — Backspace in empty composer immediately triggers delete-chat confirmation

**Status:** Fixed (2026-11-07)
**Reported:** 2026-11-
**Severity:** High (destructive, accidental)
**Tried to fix:** multiple times without success

### Description
Pressing backspace in the composer (empty input) immediately pops up a confirmation to delete the chat permanently. This is easily triggered accidentally and is a destructive action bound to a trivial keystroke.

### Past attempts
We have tried to fix this several times; the accidental-trigger behavior keeps resurfacing.

### Proposed solution (direction)
Do **not** bind destructive session deletion to a plain backspace at all. Instead:
- Provide an explicit slash command: `/delete-session`.
- Only after that command is entered should the confirmation dialog pop up.
- Remove the backspace shortcut from the session-deletion flow entirely (no accidental path to destruction).

### Expected behavior
- Backspace in the composer only edits the input text — never triggers deletion.
- `/delete-session` opens the permanent-delete confirmation dialog, and requires explicit confirmation there.

---

## BUG-003 — New session via "/new" is not auto-selected in the chat

**Status:** Fixed (2026-11-07)
**Reported:** 2026-11-
**Severity:** Medium

### Description
When creating a new session with `/new`, the new session is not automatically selected in the chat. Instead the other (previous) session stays selected, or nothing happens at all. The new session does appear as an "interactive session" in the navigation but doesn't become the active one.

### Proposed solution (direction)
- Do **not** update the navigation bar (session list) immediately on `/new` — don't show the freshly created session right away.
- Only add + highlight the new session in the navigation bar **after the first user message is sent** from it (i.e. when it becomes non-empty/interactive).
- From then on, everything works as currently: renaming happens in the background after the first message, and the rest of the lifecycle proceeds as it already does.

### Expected behavior
- `/new` puts the composer into a fresh empty state with no visible selection change or stray new entry in the nav bar.
- On the first user message: the session is created/inserted into the nav list, highlighted/selected, and continues with existing background-renaming behavior.

---

## BUG-004 — OPTION+Backspace stops at punctuation instead of deleting the whole "word up to next space"

**Status:** Fixed (2026-11-07)
**Reported:** 2026-11-
**Severity:** Low-Medium

### Description
Fast word-deletion with OPTION+Backspace in the composer works only if the word contains no punctuation. Commas, dots, and other characters get treated as word boundaries, so a single press deletes only a fragment (e.g. `hello,` leaves `hello,` partially behind or requires multiple presses).

### Proposed solution (direction)
Redefine "word" for the delete-one-word gesture as **everything up to the next space**:
- OPTION+Backspace should delete from the cursor back to (and including) the nearest preceding **space**, regardless of punctuation or other special characters along the way.
- So `foo,bar buzz` with the cursor at the end deletes `buzz`; another press deletes `foo,bar` (comma included) in one go.

### Expected behavior
- One OPTION+Backspace press = exactly one space-delimited chunk removed, punctuation included.

---
