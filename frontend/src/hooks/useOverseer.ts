// ---------------------------------------------------------------------------
// useOverseer — overseer run history, inspector drawer state, and live
// event handling.
//
// Owns the overseer run history for the active session (fetched from
// GET /api/sessions/:id/overseer/runs), the open/closed state of the
// OverseerDrawer, the run id highlighted from [Inspect Run], and the
// "active" pulse used by the top header pill. Reacts to
// `overseer_run_completed` SystemEvents over WebSocket by refetching the
// run history and pulsing the pill.
// ---------------------------------------------------------------------------

import { useCallback, useEffect, useRef, useState } from "react"
import { api } from "../api/client"
import type {
  OverseerRunRecord,
  Session,
  SessionId,
  SystemEvent,
} from "../types"

interface UseOverseerOptions {
  activeSession: Session | null
  /** Register a listener for live SystemEvent payloads. */
  onEvent: (listener: (event: SystemEvent) => void) => () => void
}

interface UseOverseerReturn {
  /** Overseer run history for the active session, newest first. */
  runs: OverseerRunRecord[]
  /** Whether the overseer inspector drawer is open. */
  open: boolean
  /** Open the overseer inspector drawer. */
  openDrawer: () => void
  /** Close the overseer inspector drawer. */
  closeDrawer: () => void
  /** Run id highlighted with an amber border (set from [Inspect Run]). */
  highlightedRunId: SessionId | null
  /** Set the highlighted run id. */
  setHighlightedRunId: (runId: SessionId | null) => void
  /** Whether the top header overseer pill is pulsing. */
  active: boolean
}

export function useOverseer({
  activeSession,
  onEvent,
}: UseOverseerOptions): UseOverseerReturn {
  const [runs, setRuns] = useState<OverseerRunRecord[]>([])
  const [open, setOpen] = useState(false)
  const [highlightedRunId, setHighlightedRunId] = useState<SessionId | null>(null)
  const [active, setActive] = useState(false)
  /** Mounted guard for async fetches triggered by WebSocket events. */
  const mountedRef = useRef(true)

  useEffect(() => {
    mountedRef.current = true
    return () => {
      mountedRef.current = false
    }
  }, [])

  // Refresh run history whenever the active session changes.
  useEffect(() => {
    let mounted = true
    const refresh = async (): Promise<void> => {
      if (activeSession === null) {
        if (mounted) setRuns([])
        return
      }
      try {
        const next = await api.fetchOverseerRuns(activeSession.id)
        if (mounted) setRuns(next)
      } catch {
        if (mounted) setRuns([])
      }
    }
    refresh()
    return () => {
      mounted = false
    }
  }, [activeSession?.id])

  // Dispatch live overseer events: refetch history and pulse the header pill.
  const handleEvent = useCallback(
    (event: SystemEvent): void => {
      if (event.type !== "overseer_run_completed") {
        return
      }
      if (event.session_id !== activeSession?.id) {
        return
      }
      setActive(true)
      setTimeout(() => setActive(false), 2500)
      void api
        .fetchOverseerRuns(event.session_id)
        .then((next): void => {
          if (mountedRef.current) {
            setRuns(next)
          }
        })
    },
    [activeSession?.id],
  )

  useEffect(() => {
    const unsubscribe = onEvent(handleEvent)
    return () => {
      unsubscribe()
    }
  }, [onEvent, handleEvent])

  return {
    runs,
    open,
    openDrawer: (): void => setOpen(true),
    closeDrawer: (): void => setOpen(false),
    highlightedRunId,
    setHighlightedRunId,
    active,
  }
}
