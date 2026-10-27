// ---------------------------------------------------------------------------
// useAbortWorkflow — double-ESC cancellation workflow.
//
// First ESC arms a "press ESC again to abort" warning; a second ESC within
// 1.5s aborts the active turn. `onAbort` is responsible for dispatching the
// cancellation token (e.g. to the server and running subagents). `onResume`
// clears the interrupted state.
// ---------------------------------------------------------------------------

import { useCallback, useEffect, useRef, useState } from "react"

interface UseAbortWorkflowOptions {
  onAbort: () => void
  onResume: () => void
  /** Whether a command modal is open (abort keys are ignored while true). */
  hasOpenModal: boolean
}

interface UseAbortWorkflowReturn {
  abortWarning: boolean
  aborted: boolean
  /** Mark the turn as interrupted (e.g. from the [interrupt] button). */
  setAborted: (aborted: boolean) => void
  handleResume: () => void
}

const ABORT_WINDOW_MS = 1500

export function useAbortWorkflow({
  onAbort,
  onResume,
  hasOpenModal,
}: UseAbortWorkflowOptions): UseAbortWorkflowReturn {
  const [abortWarning, setAbortWarning] = useState(false)
  const [aborted, setAborted] = useState(false)
  const abortTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null)

  useEffect(() => {
    if (hasOpenModal) {
      return
    }
    const onKeyDown = (event: KeyboardEvent): void => {
      if (event.key !== "Escape") {
        return
      }
      if (abortWarning) {
        if (abortTimerRef.current !== null) {
          clearTimeout(abortTimerRef.current)
          abortTimerRef.current = null
        }
        setAbortWarning(false)
        setAborted(true)
        onAbort()
        return
      }
      setAbortWarning(true)
      abortTimerRef.current = setTimeout((): void => {
        abortTimerRef.current = null
        setAbortWarning(false)
      }, ABORT_WINDOW_MS)
    }
    window.addEventListener("keydown", onKeyDown)
    return (): void => {
      window.removeEventListener("keydown", onKeyDown)
      if (abortTimerRef.current !== null) {
        clearTimeout(abortTimerRef.current)
        abortTimerRef.current = null
      }
    }
  }, [hasOpenModal, abortWarning, onAbort])

  const handleResume = useCallback((): void => {
    setAborted(false)
    onResume()
  }, [onResume])

  return { abortWarning, aborted, setAborted, handleResume }
}
