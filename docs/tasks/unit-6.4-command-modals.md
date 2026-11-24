# Task: Implement Unit 6.4 — Centered Command Modals & Slash Commands

## Objective
Implement centered floating command modals in the terminal aesthetic in `frontend/src/components/modals/` (`ModelPickerModal.tsx`, `SessionsModal.tsx`, `OverseerModal.tsx`, `QuestionModal.tsx`, `HelpModal.tsx`), interactive slash commands (`/models`, `/sessions`, `/overseer`, `/summary`, `/compact`, `/clear`, `/help`), and the double-ESC cancellation workflow.

## Scope of Work

1. **Model Picker Modal (`frontend/src/components/modals/ModelPickerModal.tsx`):**
   - Centered terminal-style palette with `esc` badge.
   - Search input filter + keyboard navigation (Arrow Up/Down, Enter).
   - Grouped sections: `Recent` models and grouped providers (`Anthropic`, `OpenAI`, `Gemini`, `Local`).
   - Active model highlighted with cyan indicator dot (`●`).
   - Tags on right: `Free`, context window size.
   - Footer shortcuts: `Connect integration (ctrl+a)`, `Favorite (ctrl+f)`.

2. **Sessions Switcher Modal (`frontend/src/components/modals/SessionsModal.tsx`):**
   - Centered palette with search filter across session titles and IDs.
   - Date-grouped listing (`Today`, `Yesterday`, `Older`).
   - **Multi-Project Directory Badges:**
     - Toggle shortcut: `all projects (ctrl+a)` toggles between Current Project and All Projects view, displaying directory tags/badges next to session names.
   - Active session marked with cyan dot (`●`).
   - Footer actions: `delete (ctrl+d)`, `rename (ctrl+r)`, `all projects (ctrl+a)`.

3. **Overseer Modal (`frontend/src/components/modals/OverseerModal.tsx`):**
   - Centered configuration modal.
   - Master toggle: `Enable Overseer (disabled by default)`.
   - Checkbox list of recipes:
     - `watcher.md (every 30 msgs / 30m drift guard)`
     - `onstop.md (stall recovery & post-compaction poke)`
     - `compact.md (custom compaction threshold rules)`
   - Status indicators and auto-scaffolding notes.

4. **Question Modal (`frontend/src/components/modals/QuestionModal.tsx`):**
   - Interactive modal rendered when the `question` tool is called.
   - Single or multi-select option list, keyboard selection, custom write-in input, Submit / Skip buttons.

5. **Slash Commands & Double-ESC Abort (`frontend/src/components/chat/ChatView.tsx` & `App.tsx`):**
   - Detects commands starting with `/`:
     - `/models`, `/sessions`, `/overseer`, `/summary`, `/compact`, `/clear`, `/help`.
   - **Double-ESC Cancellation:**
     - Pressing ESC once shows floating warning: `Press ESC again to abort`.
     - Pressing ESC again within 1.5s immediately dispatches cancellation token to active turn and running subagents, marking them red (`Interrupted`) with a `Resume` button.

6. **Ground Rules:**
   - Target ≤ 350 lines per component; hard cap 500 lines.
   - Pure TypeScript, zero `any` types.
   - Verification: `npm run build` and `npm run lint` succeed with zero errors.
