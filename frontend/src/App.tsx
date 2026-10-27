// ---------------------------------------------------------------------------
// App shell — responsive dark-mode layout.
//
// Top navigation bar: project title, active session chip, model selector
// button, overseer status pill, connection status indicator.
//
// Main viewport: chat stream (Unit 6.2).
// Right sidebar: telemetry + subagent placeholders (Unit 6.3).
// Centered floating command modals (Unit 6.4), hosted by ModalsHost with
// state owned by the useCommandModals hook.
//
// Data is loaded from mahcode-server at http://127.0.0.1:4040; when the
// daemon is not running the UI degrades gracefully into a disconnected
// state instead of throwing.
// ---------------------------------------------------------------------------

import { useCallback, useEffect, useState } from "react"
import { api } from "./api/client"
import { useWebSocket } from "./hooks/useWebSocket"
import { useCommandModals } from "./hooks/useCommandModals"
import { useSessionActions } from "./hooks/useSessionActions"
import { Button } from "@/components/ui/Button"
import { Badge } from "@/components/ui/Badge"
import { Spinner } from "@/components/ui/Spinner"
import { Sidebar } from "@/components/sidebar/Sidebar"
import { SubagentDrawer } from "@/components/sidebar/SubagentDrawer"
import { ChatView } from "@/components/chat/ChatView"
import { ModalsHost } from "@/components/modals/ModalsHost"
import type {
  ModelInfo,
  Project,
  Session,
  SessionId,
  SystemEvent,
} from "./types"
import { SessionStatus } from "./types"

export function App(): JSX.Element {
  const [sessions, setSessions] = useState<Session[]>([])
  const [activeSession, setActiveSession] = useState<Session | null>(null)
  const [models, setModels] = useState<ModelInfo[]>([])
  const [projects, setProjects] = useState<Project[]>([])
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<string | null>(null)

  /** Child subagent sessions of the active session. */
  const [subagents, setSubagents] = useState<Session[]>([])
  /** Child session currently opened in the view-only inspector drawer. */
  const [selectedSubagentSessionId, setSelectedSubagentSessionId] = useState<SessionId | null>(null)
  /** Whether the right-hand telemetry sidebar is collapsed. */
  const [sidebarCollapsed, setSidebarCollapsed] = useState(false)
  /** Latest tool name observed per tracked subagent session. */
  const [subagentCurrentTool, setSubagentCurrentTool] = useState<Record<SessionId, string>>({})
  /** Subagent sessions marked interrupted by an abort (red badge). */
  const [interruptedSubagents, setInterruptedSubagents] = useState<SessionId[]>([])

  const {
    status: wsStatus,
    sendMessage,
    cancelSession,
    subscribe,
    onEvent,
    ping,
  } = useWebSocket()
  const connected = wsStatus === "open"
  const activeModel = models.find((model) => model.isActive) ?? models[0] ?? null

  const {
    handleCreateSession,
    handleSwitchSession,
    handleDeleteSession,
    handleRenameSession,
  } = useSessionActions({
    sessions,
    activeSession,
    setSessions,
    setActiveSession,
    setError,
  })

  // Question tool answers have no backend endpoint yet; the modal is the UI
  // contract for the interaction.
  const handleQuestionSubmit = useCallback((_answers: string[]): void => {
    // no-op: answers are captured by the question modal UI
  }, [])
  const handleQuestionSkip = useCallback((): void => {
    // no-op
  }, [])

  // Double-ESC abort: cancel the active turn and mark running subagents
  // interrupted so they render red in the sidebar and inspector drawer.
  const handleAbort = useCallback((): void => {
    if (activeSession === null) {
      return
    }
    cancelSession(activeSession.id)
    setInterruptedSubagents(
      subagents
        .filter((session) => session.status === SessionStatus.Running)
        .map((session) => session.id),
    )
  }, [activeSession, cancelSession, subagents])

  const handleResume = useCallback((): void => {
    setInterruptedSubagents([])
  }, [])

  const {
    showModelPicker,
    showSessions,
    showOverseer,
    showHelp,
    questionPayload,
    overseerEnabled,
    closeModelPicker,
    closeSessions,
    closeOverseer,
    closeHelp,
    closeQuestion,
    handleSlashCommand,
    handleToggleOverseer,
    handleToggleOverseerRecipe,
    handleQuestionSubmit: handleQuestionSubmitFromHook,
    handleQuestionSkip: handleQuestionSkipFromHook,
    overseerRecipeList,
  } = useCommandModals({
    onQuestionSubmit: handleQuestionSubmit,
    onQuestionSkip: handleQuestionSkip,
  })

  useEffect(() => {
    let mounted = true
    const bootstrap = async (): Promise<void> => {
      try {
        const [sessionList, modelList] = await Promise.all([
          api.fetchSessions(),
          api.fetchModels(),
        ])
        if (!mounted) return
        setSessions(sessionList)
        setModels(modelList)
        if (sessionList.length > 0) {
          setActiveSession(sessionList[0] ?? null)
        }
        // Project list is non-fatal: the session switcher degrades to an
        // empty directory badge when it cannot be fetched.
        try {
          const projectList = await api.fetchProjects()
          if (!mounted) return
          setProjects(projectList)
        } catch {
          if (!mounted) return
        }
      } catch (err) {
        if (!mounted) return
        setError(
          err instanceof Error ? err.message : "failed to connect to mahcode-server",
        )
      } finally {
        if (mounted) setLoading(false)
      }
    }
    bootstrap()
    return () => {
      mounted = false
    }
  }, [])

  useEffect(() => {
    subscribe(activeSession?.id ?? null)
    const pingTimer = setInterval(ping, 30_000)
    return () => clearInterval(pingTimer)
  }, [subscribe, ping, activeSession?.id])

  // Refresh the child subagent list whenever the active session changes.
  useEffect(() => {
    let mounted = true
    const refresh = async (): Promise<void> => {
      if (activeSession === null) {
        if (mounted) setSubagents([])
        return
      }
      try {
        const list = await api.fetchSessions()
        if (!mounted) return
        setSubagents(
          list.filter((session) => session.parent_session_id === activeSession.id),
        )
      } catch {
        if (mounted) setSubagents([])
      }
    }
    refresh()
    return () => {
      mounted = false
    }
  }, [activeSession?.id])

  // Dispatch live SystemEvent variants into subagent state.
  const handleEvent = useCallback((event: SystemEvent): void => {
    switch (event.type) {
      case "subagent_spawned": {
        if (event.parent_session_id !== activeSession?.id) {
          return
        }
        void api
          .fetchSession(event.child_session_id)
          .then((child): void => {
            setSubagents((prev) =>
              prev.some((session) => session.id === child.id)
                ? prev
                : [child, ...prev],
            )
          })
        return
      }
      case "subagent_completed": {
        if (event.parent_session_id !== activeSession?.id) {
          return
        }
        setSubagents((prev) =>
          prev.map((session) =>
            session.id === event.child_session_id
              ? {
                  ...session,
                  status: event.success
                    ? SessionStatus.Completed
                    : SessionStatus.Faulted,
                }
              : session,
          ),
        )
        setSubagentCurrentTool((prev) => {
          const next = { ...prev }
          delete next[event.child_session_id]
          return next
        })
        return
      }
      case "tool_started": {
        if (!subagents.some((session) => session.id === event.session_id)) {
          return
        }
        setSubagentCurrentTool((prev) => ({
          ...prev,
          [event.session_id]: event.tool_name,
        }))
        return
      }
      case "tool_completed": {
        if (!subagents.some((session) => session.id === event.session_id)) {
          return
        }
        setSubagentCurrentTool((prev) => {
          const next = { ...prev }
          delete next[event.session_id]
          return next
        })
        return
      }
      default:
        return
    }
  }, [activeSession?.id, subagents])

  useEffect(() => {
    const unsubscribe = onEvent(handleEvent)
    return () => {
      unsubscribe()
    }
  }, [onEvent, handleEvent])

  const hasOpenModal =
    showModelPicker || showSessions || showOverseer || showHelp || questionPayload !== null

  return (
    <div className="flex h-screen flex-col bg-terminal-bg text-terminal-text selection:bg-terminal-accent/30">
      <nav className="flex-shrink-0 z-20 flex h-12 shrink-0 items-center gap-3 border-b border-terminal-border bg-[#0a0a0a]/80 backdrop-blur-md px-4">
        <div className="flex items-center gap-2">
          <span className="font-mono font-bold text-terminal-accent tracking-tight">mahcode</span>
          <span className="mx-0.5 w-0.5 h-0.5 rounded-full bg-terminal-accent" />
        </div>

        <div className="hidden md:flex flex-1 items-center justify-center gap-3">
          {activeSession ? (
            <div className="flex items-center gap-2 px-3 py-1 rounded-full border border-terminal-border bg-terminal-surface/50">
              <Badge
                variant={
                  activeSession.status === SessionStatus.Running
                    ? "running"
                    : "idle"
                }
                size="sm"
              />
              <span
                className="text-[11px] font-mono text-terminal-text truncate max-w-[160px]"
                title={activeSession.title ?? "(untitled)"}
              >
                {activeSession.title ?? "(untitled)"}
              </span>
            </div>
          ) : (
            <span className="text-[11px] font-mono text-terminal-muted uppercase tracking-wider">
              no active session
            </span>
          )}
        </div>

        <div className="ml-auto flex items-center gap-2">
          <Button
            variant="outline"
            size="sm"
            disabled={loading || !connected}
            onClick={handleCreateSession}
          >
            new session
          </Button>
          <Button
            variant="ghost"
            size="sm"
            disabled={loading || models.length === 0}
          >
            {models[0]?.provider ?? "model"}
          </Button>
          <Badge variant="overseer" size="sm">
            overseer
          </Badge>
          <div className="flex items-center gap-1">
            <span
              className={`w-1.5 h-1.5 rounded-full ${
                connected ? "bg-terminal-accent animate-pulse" : "bg-terminal-muted"
              }`}
              aria-label="connection status"
            />
            <span className="text-[10px] font-mono text-terminal-muted uppercase tracking-wider">
              {connected ? "connected" : "disconnected"}
            </span>
          </div>
        </div>
      </nav>

      {error && (
        <div className="flex-shrink-0 px-4 py-2 border-b border-terminal-border/50 bg-terminal-danger/10">
          <span className="text-[11px] font-mono text-terminal-danger">
            {error}
          </span>
        </div>
      )}

      <div className="flex-1 flex overflow-hidden">
        <aside className="flex-shrink-0 hidden md:flex flex-col w-80 border-r border-terminal-border bg-terminal-surface/50">
          <div className="flex h-12 shrink-0 items-center justify-between border-b border-terminal-border bg-terminal-bg/40 px-3">
            <span className="text-[10px] font-mono font-semibold text-terminal-muted uppercase tracking-wider">
              sessions
            </span>
            <Button
              variant="ghost"
              size="sm"
              onClick={handleCreateSession}
              disabled={loading || !connected}
            >
              <span className="text-[10px]">new</span>
            </Button>
          </div>
          <div className="flex-1 overflow-y-auto scrollbar-thin p-2 space-y-1">
            {sessions.length === 0 ? (
              <div className="text-[11px] text-terminal-muted text-center py-6 font-mono">
                no sessions
              </div>
            ) : (
              sessions.map((session) => (
                <button
                  key={session.id}
                  className="flex w-full cursor-pointer items-center gap-2 px-3 py-1.5 rounded border text-left transition-colors"
                  onClick={() => setActiveSession(session)}
                >
                  <Badge
                    variant={
                      session.status === SessionStatus.Running
                        ? "running"
                        : "idle"
                    }
                    size="sm"
                  />
                  <span
                    className={`text-[11px] font-mono truncate ${
                      session.id === activeSession?.id
                        ? "text-terminal-accent"
                        : "text-terminal-muted hover:text-terminal-text"
                    }`}
                  >
                    {session.title ?? "(untitled)"}
                  </span>
                </button>
              ))
            )}
          </div>
        </aside>

        <main className="flex-1 min-w-0 flex flex-col relative">
          {activeSession ? (
            <ChatView
              session={activeSession}
              connected={connected}
              model={models[0]?.provider ?? null}
              sendMessage={sendMessage}
              subscribe={subscribe}
              onEvent={onEvent}
              onSlashCommand={handleSlashCommand}
              onAbort={handleAbort}
              onResume={handleResume}
              hasOpenModal={hasOpenModal}
            />
          ) : (
            <div className="absolute inset-0 z-0 flex flex-col items-center justify-center text-terminal-muted pointer-events-none">
              <div className="flex flex-col items-center gap-3">
                <Spinner size={32} className={connected ? "" : "opacity-40"} />
                <p className="text-xs font-mono">
                  {connected ? "stream ready" : "connecting to mahcode-server…"}
                </p>
              </div>
              <p className="text-[10px] text-terminal-muted mt-2 font-mono">
                select a session to start chatting
              </p>
            </div>
          )}
        </main>

        <Sidebar
          session={activeSession}
          subagents={subagents}
          selectedSubagentSessionId={selectedSubagentSessionId}
          activeToolBySubagent={subagentCurrentTool}
          interruptedIds={interruptedSubagents}
          onSelectSubagent={(sessionId): void => {
            setSelectedSubagentSessionId(sessionId)
          }}
          collapsed={sidebarCollapsed}
          onToggleCollapse={(): void => setSidebarCollapsed((prev) => !prev)}
          connected={connected}
        />

        {/* Reopen trigger when the sidebar is collapsed. */}
        {sidebarCollapsed && (
          <button
            type="button"
            onClick={(): void => setSidebarCollapsed(false)}
            className="absolute right-0 top-1/2 -mt-2 z-20 flex items-center gap-1.5 px-3 py-1.5 rounded-l border border-terminal-border bg-terminal-surface text-[10px] font-mono text-terminal-text shadow-lg"
            aria-label="Expand telemetry sidebar"
          >
            <span className="text-terminal-accent">›</span> telemetry
          </button>
        )}

        <SubagentDrawer
          session={
            subagents.find((session) => session.id === selectedSubagentSessionId) ?? null
          }
          open={selectedSubagentSessionId !== null}
          onClose={(): void => setSelectedSubagentSessionId(null)}
          interruptedIds={interruptedSubagents}
        />

        <ModalsHost
          showModelPicker={showModelPicker}
          showSessions={showSessions}
          showOverseer={showOverseer}
          showHelp={showHelp}
          questionPayload={questionPayload}
          overseerEnabled={overseerEnabled}
          closeModelPicker={closeModelPicker}
          closeSessions={closeSessions}
          closeOverseer={closeOverseer}
          closeHelp={closeHelp}
          closeQuestion={closeQuestion}
          models={models}
          activeModel={activeModel}
          sessions={sessions}
          projects={projects}
          activeProjectId={activeSession?.project_id ?? null}
          activeSessionId={activeSession?.id ?? null}
          onSwitchSession={handleSwitchSession}
          onDeleteSession={handleDeleteSession}
          onRenameSession={handleRenameSession}
          onToggleOverseer={handleToggleOverseer}
          onToggleOverseerRecipe={handleToggleOverseerRecipe}
          onQuestionSubmit={handleQuestionSubmitFromHook}
          onQuestionSkip={handleQuestionSkipFromHook}
          overseerRecipeList={overseerRecipeList}
        />
      </div>
    </div>
  )
}
