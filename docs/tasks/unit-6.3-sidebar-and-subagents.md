# Task: Implement Unit 6.3 — Right-Hand Telemetry Sidebar & Subagent Inspector Drawer

## Objective
Implement the Right-Hand Sidebar (`frontend/src/components/sidebar/Sidebar.tsx`) and the Subagent Inspector Drawer (`frontend/src/components/sidebar/SubagentDrawer.tsx`). The sidebar provides context usage gauges and high-level running subagent monitors without cluttering the main chat. The drawer provides a slide-out, view-only real-time inspector for child subagents.

## Scope of Work

1. **Right-Hand Sidebar (`frontend/src/components/sidebar/Sidebar.tsx`):**
   - Section 1: Context Window & Token Metrics:
     - Context usage gauge (% used with color threshold: green < 60%, yellow < 85%, red >= 85%).
     - Token metrics: Total Tokens, Input, Output, Reasoning/Thinking, Cache Read/Write.
   - Section 2: Active Subagents Panel:
     - List of running or completed child subagents associated with the session.
     - Cards showing: `agent` name, truncated `task` description, status badge (`running` pulse, `completed`, `failed`, `interrupted`), elapsed duration.
     - `Inspect` button opening the subagent in the `SubagentDrawer`.
   - Section 3: Connected MCP Servers:
     - Status chips showing connected MCP servers (`mahcode-mcp: active`).

2. **Subagent Inspector Drawer (`frontend/src/components/sidebar/SubagentDrawer.tsx`):**
   - Slide-out drawer on the right side of the screen with smooth transition and backdrop overlay.
   - Header: Child session title, agent profile badge (e.g. `rust-coder`), parent session reference, status badge, close `(X)` button.
   - **View-Only Mode:** Explicit banner `Viewing child subagent transcript (view-only mode)` — no input textarea.
   - Content:
     - Displays child session prompt / task.
     - Renders child thinking trace if present (`ThinkingAccordion`).
     - Renders child tool executions using `ToolCard`.
     - Displays final child completion output.

3. **App Shell Integration (`frontend/src/App.tsx`):**
   - Wire `Sidebar` on the right side of the desktop viewport (collapsible / toggleable).
   - Track active subagent selection state (`selectedSubagentSessionId: string | null`).
   - Wire real-time subagent events from `useWebSocket` (`SystemEvent::SubagentCompleted`, `ToolStarted`, `ToolCompleted`).

4. **Ground Rules:**
   - Target ≤ 300 lines per component; hard limit 500 lines.
   - Pure TypeScript, zero `any` types.
   - Verification: `npm run build` and `npm run lint` succeed with zero errors.
