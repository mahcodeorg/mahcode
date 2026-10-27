# Task: Implement Unit 6.5 — Overseer Inspector Drawer & UI Integration

## Objective
Implement the Overseer Inspector Drawer in `frontend/src/components/sidebar/OverseerDrawer.tsx`, wire the top navigation Overseer pill to open it, connect the main chat `[Inspect Run]` button to highlight the specific evaluation record, and fetch live overseer run history from `GET /api/sessions/:id/overseer/runs` and real-time WebSocket events.

## Scope of Work

1. **Overseer Inspector Drawer (`frontend/src/components/sidebar/OverseerDrawer.tsx`):**
   - Slide-out side drawer on the right (similar to SubagentDrawer), with backdrop and Esc-to-close.
   - Header:
     - Title: `Overseer Inspection`
     - Status pill / recipe badge filter
     - Close `(X)` button
   - Timeline list of `OverseerRunRecord`s:
     - Newest or chronological evaluation runs.
     - Each card displays:
       - Recipe badge (`watcher.md`, `onstop.md`, `compact.md`)
       - Trigger chip (`message_count:30`, `onstop`, `post_compaction`)
       - Action taken badge (`none (on track)`, `send_message (poke)`, `interrupt`, `compact`)
       - Duration in ms and timestamp
       - Collapsible details accordion:
         - Messages digested count
         - Thinking CoT trace (expandable)
         - Tool calls executed (if any) with arguments
   - Highlight support: when opened with a specific `runId` (from `[Inspect Run]` button in chat), highlights the card with an amber border.

2. **Top Navigation & Chat View Wiring (`App.tsx`, `ChatView.tsx`, `MessageItem.tsx`):**
   - Header Overseer pill:
     - Displays `Overseer: Idle` or `Overseer: Active` (with pulse animation when an evaluation is underway or recent).
     - Clicking the pill opens the `OverseerDrawer`.
   - Main Chat `[Inspect Run]` button:
     - When an Overseer poke message appears, clicking `[Inspect Run]` opens `OverseerDrawer` focused on that run record.
   - Real-time updates:
     - When `SystemEvent::OverseerRunCompleted` arrives over WebSocket, prepends the new run record to the drawer timeline and briefly pulses the top header pill.

3. **Ground Rules:**
   - Target ≤ 350 lines per component; hard cap 500 lines.
   - Pure TypeScript, zero `any` types.
   - Verification: `npm run build` and `npm run lint` succeed with zero errors.
