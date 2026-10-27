# Task: Implement Unit 6.2 — Inline Main Chat Stream & Collapsible Tool/Thinking Cards

## Objective
Implement the high-fidelity inline main chat feed in `frontend/src/components/chat/` with streaming Markdown rendering, live Thinking Accordion, inline Bash and tool execution cards, Overseer supervisor poke styling, and the prompt input box.

## Scope of Work

1. **Thinking Accordion Component (`frontend/src/components/chat/ThinkingAccordion.tsx`):**
   - Shows live elapsed timer and spinner while streaming (`Thinking... (4.2s)`).
   - Once concluded, displays collapsed header: `Thought for 6s` (or token count).
   - Clicking toggles open the full Chain-of-Thought trace with subtle mono styling.

2. **Inline Tool Invocation Cards (`frontend/src/components/chat/ToolCard.tsx`):**
   - Renders strictly inline in the main chat transcript:
     - `shell`: shows `$ <command>`, stdout/stderr output in a terminal card, collapsible `(N earlier lines)` when output is long, exit status indicator.
     - `read` / `write`: displays path chip, line numbers, code preview.
     - `edit` / `patch`: displays red/green diff view showing removed and added lines.
     - General tools (`todo`, `question`, `subagent`): displays brief arguments and collapsible result card.
   - Status indicators: `running` (subtle pulse), `completed` (green check), `failed` (red cross).

3. **Message Item & Markdown Renderer (`frontend/src/components/chat/MessageItem.tsx`):**
   - User messages: clean dark bubble with avatar/icon.
   - Assistant messages:
     - Houses `ThinkingAccordion` at top if `message.thinking` is present.
     - Renders rich Markdown via `react-markdown` + `remark-gfm`.
     - Fenced code blocks have language tag and a one-click "Copy" button.
     - Houses inline `ToolCard`s associated with the message.
   - Overseer Pokes:
     - If message is from overseer (or tagged with supervisor injection), renders with an amber border and badge: `[Overseer: onstop poke]`, plus an `[Inspect Run]` action button.

4. **Chat Stream Viewport & Input Bar (`frontend/src/components/chat/ChatView.tsx`):**
   - Auto-scroll to bottom on new streaming tokens (with user-scroll override).
   - Input textarea with auto-resizing, Enter to submit, Shift+Enter for newlines.
   - While generating: shows an active `Cancel` / `Interrupt` button.
   - Token usage counter & latency / model indicator.

5. **App Shell Integration (`frontend/src/App.tsx`):**
   - Replace placeholder chat area with `ChatView`.
   - Wire `useWebSocket` events into message stream state (`ThinkingDelta`, `TokenDelta`, `ToolStarted`, `ToolCompleted`).

6. **Ground Rules:**
   - Target ≤ 300 lines per component; hard limit 500 lines.
   - Pure TypeScript, zero `any` types.
   - Verification: `npm run build` inside `frontend/` succeeds with zero errors.
