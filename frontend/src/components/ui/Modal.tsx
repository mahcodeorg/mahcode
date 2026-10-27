// ---------------------------------------------------------------------------
// Centered dialog primitive with backdrop blur, 1px border, and Esc closure.
// ---------------------------------------------------------------------------

import { useCallback, useEffect } from "react"
import { X } from "lucide-react"

export interface ModalProps {
  open: boolean
  onClose: () => void
  title?: string
  children: React.ReactNode
}

export const Modal = ({ open, onClose, title, children }: ModalProps): JSX.Element | null => {
  if (!open) {
    return null
  }

  const handleKeyDown = useCallback(
    (event: KeyboardEvent): void => {
      if (event.key === "Escape") {
        onClose()
      }
    },
    [onClose],
  )

  useEffect(() => {
    window.addEventListener("keydown", handleKeyDown)
    return () => window.removeEventListener("keydown", handleKeyDown)
  }, [handleKeyDown])

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center">
      <div
        className="absolute inset-0 bg-black/60 backdrop-blur-sm"
        onClick={onClose}
      />
      <div className="relative z-10 w-full max-w-md border border-terminal-border bg-terminal-surface rounded-lg shadow-2xl">
        {title ? (
          <div className="flex items-center gap-2 border-b border-terminal-border px-4 py-3">
            <h3 className="font-mono text-sm font-semibold leading-tight">{title}</h3>
            <button
              type="button"
              className="ml-auto -mx-1.5 -my-1.5 p-1.5 text-terminal-muted hover:text-terminal-text"
              onClick={onClose}
              aria-label="Close dialog"
            >
              <X size={14} strokeWidth={2} />
            </button>
          </div>
        ) : null}
        <div className="p-4">{children}</div>
        <div className="border-t border-terminal-border px-4 py-3">
          <span className="text-[10px] font-mono text-terminal-muted">esc to close</span>
        </div>
      </div>
    </div>
  )
}
