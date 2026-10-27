# Task: Implement Unit 6.1 — Frontend Workspace Scaffolding & Design System

## Objective
Initialize the React + TypeScript + Vite + Tailwind CSS workspace in `frontend/`, configure the OpenCode-inspired dark terminal design system, establish Lucide icons, create UI primitives (buttons, badges, modals, spinners), and implement the typed HTTP and WebSocket client API layer connecting to `mahcode-server` at `http://localhost:4040`.

## Scope of Work

1. **Workspace Scaffolding (`frontend/`):**
   - Initialize `frontend/package.json` with scripts:
     - `dev`: `vite`
     - `build`: `tsc && vite build`
     - `preview`: `vite preview`
   - Dependencies:
     - `react`, `react-dom`
     - `lucide-react`
     - `clsx`, `tailwind-merge`
   - Dev Dependencies:
     - `typescript`, `@types/react`, `@types/react-dom`
     - `vite`, `@vitejs/plugin-react`
     - `tailwindcss`, `postcss`, `autoprefixer`
   - Configuration files:
     - `frontend/vite.config.ts` (proxies `/api` and `/api/ws` to `http://127.0.0.1:4040`)
     - `frontend/tsconfig.json` & `frontend/tsconfig.node.json`
     - `frontend/tailwind.config.js` (custom terminal dark theme colors: zinc/neutral-950, cyan accents, subtle 1px border tokens)
     - `frontend/postcss.config.js`
     - `frontend/index.html` (title: `mahcode`, font: JetBrains Mono / Inter, dark background)

2. **Design Tokens & UI Primitives (`frontend/src/components/ui/`):**
   - `frontend/src/index.css`: Tailwind directives, custom scrollbars, subtle scanlines or terminal font smoothing.
   - UI primitives:
     - `Button`: terminal-style buttons (ghost, primary, outline, danger)
     - `Badge`: subtle status badges (running, idle, interrupted, overseer, subagent)
     - `Modal`: centered dialog with backdrop blur, 1px border, `esc` close indicator
     - `Spinner`: animated terminal status spinner

3. **API & Real-Time WebSocket Hook Layer (`frontend/src/api/` & `frontend/src/hooks/`):**
   - `frontend/src/types/index.ts`:
     - Full TypeScript interfaces matching Rust models: `Project`, `Session`, `Message`, `Role`, `TokenUsage`, `ToolCall`, `OverseerRunRecord`, `ClientCommand`, `ServerMessage`.
   - `frontend/src/api/client.ts`:
     - REST client methods: `fetchProjects`, `createProject`, `fetchSessions`, `createSession`, `updateSession`, `deleteSession`, `fetchMessages`, `fetchTranscript`, `cancelSession`, `fetchOverseerRuns`, `fetchModels`, `fetchAgents`.
   - `frontend/src/hooks/useWebSocket.ts`:
     - Connects to `/api/ws` (with auto-reconnect).
     - Subscribes to target session.
     - Dispatches incoming `SystemEvent` (ThinkingDelta, TokenDelta, StepProgress, ToolStarted, ToolCompleted, OverseerRunCompleted) to listeners.
     - Provides methods: `sendMessage`, `cancelSession`, `ping`.

4. **App Shell Layout (`frontend/src/App.tsx`):**
   - Responsive dark-mode layout:
     - Top Navigation Bar (project title, active session chip, model selector button, overseer status pill, connection status indicator).
     - Main viewport placeholder for chat stream (Unit 6.2).
     - Right sidebar placeholder for telemetry and subagents (Unit 6.3).

5. **Verification:**
   - Run `npm install` inside `frontend/`.
   - Run `npm run build` inside `frontend/` — must succeed with zero TypeScript errors.
