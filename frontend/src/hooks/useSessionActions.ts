// ---------------------------------------------------------------------------
// useSessionActions — session lifecycle actions: create, switch, delete, rename.
// ---------------------------------------------------------------------------

import { useCallback, type Dispatch, type SetStateAction } from "react"
import { api } from "../api/client"
import type { Session, SessionId } from "@/types"

interface UseSessionActionsOptions {
  sessions: Session[]
  activeSession: Session | null
  setSessions: Dispatch<SetStateAction<Session[]>>
  setActiveSession: Dispatch<SetStateAction<Session | null>>
  setError: Dispatch<SetStateAction<string | null>>
}

export function useSessionActions({
  sessions,
  activeSession,
  setSessions,
  setActiveSession,
  setError,
}: UseSessionActionsOptions) {
  const handleCreateSession = useCallback(async (): Promise<void> => {
    const project = sessions[0]
    if (!project) {
      setError("no project registered yet — add a project to create a session")
      return
    }
    try {
      const session = await api.createSession({
        project_id: project.project_id,
        agent: "main",
        title: `session ${sessions.length + 1}`,
      })
      setSessions((prev) => [session, ...prev])
      setActiveSession(session)
      setError(null)
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to create session")
    }
  }, [sessions, setSessions, setActiveSession, setError])

  const handleSwitchSession = useCallback(
    (sessionId: SessionId): void => {
      setActiveSession(sessions.find((session) => session.id === sessionId) ?? null)
    },
    [sessions, setActiveSession],
  )

  const handleDeleteSession = useCallback(
    async (sessionId: SessionId): Promise<void> => {
      try {
        await api.deleteSession(sessionId)
        setSessions((prev) => prev.filter((session) => session.id !== sessionId))
        if (activeSession?.id === sessionId) {
          setActiveSession(null)
        }
      } catch (err) {
        setError(err instanceof Error ? err.message : "failed to delete session")
      }
    },
    [activeSession?.id, setSessions, setActiveSession, setError],
  )

  const handleRenameSession = useCallback(
    async (sessionId: SessionId, currentTitle: string): Promise<void> => {
      const title = window.prompt("rename session:", currentTitle)
      if (title === null || title === currentTitle) {
        return
      }
      try {
        await api.updateSession(sessionId, { title: title || null })
      } catch (err) {
        setError(err instanceof Error ? err.message : "failed to rename session")
      }
    },
    [setError],
  )

  return {
    handleCreateSession,
    handleSwitchSession,
    handleDeleteSession,
    handleRenameSession,
  }
}
