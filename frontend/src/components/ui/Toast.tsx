// ---------------------------------------------------------------------------
// Toast — transient notification used for slash-command feedback.
// Self-dismisses after 3 seconds.
// ---------------------------------------------------------------------------

import { useEffect } from "react"
import { AlertTriangle, Circle } from "lucide-react"

export interface ToastProps {
  id: string
  message: string
  variant: "info" | "error"
  onDismiss: (id: string) => void
}

export function Toast({
  id,
  message,
  variant,
  onDismiss,
}: ToastProps): JSX.Element {
  useEffect((): (() => void) => {
    const timer = setTimeout((): void => onDismiss(id), 3000)
    return (): void => clearTimeout(timer)
  }, [id, onDismiss])

  const isError = variant === "error"

  return (
    <div
      role="status"
      aria-live="polite"
      className={`
        flex items-center gap-2 px-3 py-2 rounded border text-[10px] font-mono
        ${isError
          ? "border-terminal-danger/50 bg-terminal-danger/10 text-terminal-danger"
          : "border-terminal-accent/40 bg-terminal-accent/5 text-terminal-accent"
      }`}
    >
      {isError ? (
        <AlertTriangle size={14} className="shrink-0" />
      ) : (
        <Circle size={4} className="shrink-0" />
      )}
      <span className="text-terminal-text">{message}</span>
      <button
        type="button"
        onClick={() => onDismiss(id)}
        className="ml-auto -mx-1.5 -my-1.5 p-1.5 opacity-50 hover:opacity-100"
        aria-label="Dismiss"
      />
    </div>
  )
}
