// ---------------------------------------------------------------------------
// useSubagents — child subagent session list, current tool per subagent, and
// live event handling.
//
// Owns the child subagent list of the active session plus the subagent
// portions of the SystemEvent dispatch (spawned, completed, tool start /
// completion). Reacts to live events over WebSocket and keeps the sidebar
// and inspector drawer state in sync.
// ---------------------------------------------------------------------------

import { useCallback, useEffect, useState } from "react"
import { api } from "../api/client"
import { SessionStatus } from "../types"
import type { Session, SessionId, SystemEvent } from "../types"

interface UseSubagentsOptions {
  activeSession: Session | null
  /** Register a listener for live SystemEvent payloads. */
  onEvent: (listener: (event: SystemEvent) => void) => () => void
}

interface UseSubagentsReturn {
  /** Child subagent sessions of the active session. */
  subagents: Session[]
  /** Latest tool name observed per tracked subagent session. */
  subagentCurrentTool: Record<SessionId, string>
  /** Subagent sessions marked interrupted by an abort (red badge). */
  interruptedSubagents: SessionId[]
  /** Mark running subagents interrupted (red badge) after an abort. */
  setInterruptedSubagents: (ids: SessionId[]) => void
  /** Clear interrupted subagent marks (resume). */
  clearInterruptedSubagents: () => void
}

export function useSubagents({
  activeSession,
  onEvent,
}: UseSubagentsOptions): UseSubagentsReturn {
  const [subagents, setSubagents] = useState<Session[]>([])
  const [subagentCurrentTool, setSubagentCurrentTool] = useState<Record<SessionId, string>>({})
  const [interruptedSubagents, setInterruptedSubagents] = useState<SessionId[]>([])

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

  const clearInterruptedSubagents = useCallback((): void => {
    setInterruptedSubagents([])
  }, [])

  return {
    subagents,
    subagentCurrentTool,
    interruptedSubagents,
    setInterruptedSubagents,
    clearInterruptedSubagents,
  }
}
