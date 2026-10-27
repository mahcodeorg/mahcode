// ---------------------------------------------------------------------------
// HelpModal — centered palette listing slash commands and keyboard shortcuts.
// ---------------------------------------------------------------------------

import { X } from "lucide-react"
import { Modal } from "@/components/ui/Modal"

interface HelpModalProps {
  open: boolean
  onClose: () => void
}

interface CommandRow {
  command: string
  description: string
}

const SLASH_COMMANDS: CommandRow[] = [
  { command: "/models", description: "open the model picker" },
  { command: "/sessions", description: "switch between sessions" },
  { command: "/overseer", description: "open overseer configuration" },
  { command: "/summary", description: "summarize the current session" },
  { command: "/compact", description: "trigger a compaction cycle" },
  { command: "/clear", description: "clear the input draft" },
  { command: "/help", description: "show this help" },
]

const SHORTCUTS: Array<{ key: string; description: string }> = [
  { key: "esc", description: "close modal / dismiss warning" },
  { key: "esc + esc", description: "abort the active turn within 1.5s" },
  { key: "↑ ↓", description: "navigate lists in modals" },
  { key: "enter", description: "select / submit" },
  { key: "space", description: "toggle options in question modal" },
  { key: "ctrl+a", description: "connect integration / favorite model / all projects" },
  { key: "ctrl+d", description: "delete selected session" },
  { key: "ctrl+r", description: "rename selected session" },
]

export function HelpModal({ open, onClose }: HelpModalProps): JSX.Element | null {
  if (!open) {
    return null
  }

  return (
    <Modal open={open} onClose={onClose}>
      <div className="flex flex-col gap-4">
        <div className="flex items-center justify-between border-b border-terminal-border px-4 py-3">
          <span className="font-mono font-semibold text-terminal-text">
            help
          </span>
          <button
            type="button"
            onClick={onClose}
            className="-mx-1.5 -my-1.5 p-1.5 text-terminal-muted hover:text-terminal-text"
            aria-label="Close dialog"
          >
            <X size={14} strokeWidth={2} />
          </button>
        </div>

        <div className="px-4 space-y-4">
          <section>
            <span className="block px-3 py-1 text-[9px] font-mono text-terminal-muted uppercase tracking-wider">
              slash commands
            </span>
            <div className="space-y-1">
              {SLASH_COMMANDS.map((row) => (
                <div
                  key={row.command}
                  className="flex items-center justify-between gap-4 px-3 py-1.5 rounded border border-transparent hover:bg-terminal-surface/40"
                >
                  <span className="flex-shrink-0 font-mono text-sm text-terminal-accent">
                    {row.command}
                  </span>
                  <span className="flex-1 text-[10px] font-mono text-terminal-muted truncate">
                    {row.description}
                  </span>
                </div>
              ))}
            </div>
          </section>

          <section>
            <span className="block px-3 py-1 text-[9px] font-mono text-terminal-muted uppercase tracking-wider">
              keyboard shortcuts
            </span>
            <div className="space-y-1">
              {SHORTCUTS.map((shortcut) => (
                <div
                  key={shortcut.key}
                  className="flex items-center justify-between gap-4 px-3 py-1.5 rounded border border-transparent hover:bg-terminal-surface/40"
                >
                  <span className="flex-shrink-0 font-mono text-sm text-terminal-accent">
                    {shortcut.key}
                  </span>
                  <span className="flex-1 text-[10px] font-mono text-terminal-muted truncate">
                    {shortcut.description}
                  </span>
                </div>
              ))}
            </div>
          </section>
        </div>

        <div className="border-t border-terminal-border px-4 py-3 text-right text-[10px] font-mono text-terminal-muted">
          esc to close
        </div>
      </div>
    </Modal>
  )
}
