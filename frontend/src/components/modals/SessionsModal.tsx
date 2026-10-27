// ---------------------------------------------------------------------------
// SessionsModal — centered palette for switching between sessions.
//
// - Search filter across session titles and IDs.
// - Date-grouped listing: `Today`, `Yesterday`, `Older`.
// - Multi-project directory badges: `all projects (ctrl+a)` toggles between
//   Current Project and All Projects view, showing directory tags next to
//   session names.
// - Active session marked with a cyan dot (●).
// - Footer actions: `delete (ctrl+d)`, `rename (ctrl+r)`, `all projects (ctrl+a)`.
// ---------------------------------------------------------------------------

import { useCallback, useEffect, useMemo, useRef, useState } from "react"
import { Search, X } from "lucide-react"
import { Button } from "@/components/ui/Button"
import { Modal } from "@/components/ui/Modal"
import { cn } from "@/components/ui"
import type { Project, Session, SessionId } from "@/types"
import { SessionStatus } from "@/types"

interface SessionsModalProps {
  open: boolean
  onClose: () => void
  sessions: Session[]
  projects: Project[]
  activeProjectId: string | null
  activeSessionId: SessionId | null
  onSwitch: (sessionId: SessionId) => void
  onDelete: (sessionId: SessionId) => void
  onRename: (sessionId: SessionId, currentTitle: string) => void
}

function sessionDayKey(createdAt: string): "today" | "yesterday" | "older" {
  const day = new Date(createdAt)
  day.setHours(0, 0, 0, 0)
  const today = new Date()
  today.setHours(0, 0, 0, 0)
  const yesterday = new Date(today)
  yesterday.setDate(yesterday.getDate() - 1)
  if (day.getTime() === today.getTime()) {
    return "today"
  }
  if (day.getTime() === yesterday.getTime()) {
    return "yesterday"
  }
  return "older"
}

function projectBasename(projects: Project[], projectId: string): string {
  const project = projects.find((p) => p.id === projectId)
  if (!project) {
    return "unknown"
  }
  return project.path.split("/").filter(Boolean).pop() ?? project.name
}

export function SessionsModal({
  open,
  onClose,
  sessions,
  projects,
  activeProjectId,
  activeSessionId,
  onSwitch,
  onDelete,
  onRename,
}: SessionsModalProps): JSX.Element | null {
  const inputRef = useRef<HTMLInputElement>(null)
  const [query, setQuery] = useState("")
  const [mode, setMode] = useState<"current" | "all">("current")
  const [highlighted, setHighlighted] = useState(-1)
  const [selectedId, setSelectedId] = useState<SessionId | null>(null)

  const filteredSessions = useMemo(() => {
    const q = query.toLowerCase()
    let list = sessions
    if (mode === "current" && activeProjectId !== null) {
      list = list.filter((session) => session.project_id === activeProjectId)
    }
    return list.filter(
      (session) =>
        (session.title ?? "").toLowerCase().includes(q) ||
        session.id.toLowerCase().includes(q),
    )
  }, [sessions, query, mode, activeProjectId])

  const grouped = useMemo(() => {
    const map = new Map<"today" | "yesterday" | "older", Session[]>([
      ["today", []],
      ["yesterday", []],
      ["older", []],
    ])
    for (const session of filteredSessions) {
      map.get(sessionDayKey(session.created_at))?.push(session)
    }
    for (const bucket of map.values()) {
      bucket.sort(
        (a, b) =>
          new Date(b.updated_at).getTime() - new Date(a.updated_at).getTime(),
      )
    }
    return map
  }, [filteredSessions])

  const flatRows = useMemo(() => {
    const rows: Session[] = []
    for (const bucket of grouped.values()) {
      rows.push(...bucket)
    }
    return rows
  }, [grouped])

  const groupedByKey = useMemo(
    () => new Map<string, Session[]>(grouped),
    [grouped],
  )

  const isActive = (session: Session): boolean => session.id === activeSessionId
  const isSelected = (session: Session): boolean => session.id === selectedId

  useEffect(() => {
    if (open && inputRef.current !== null) {
      inputRef.current.focus()
    }
  }, [open])

  const handleSwitch = useCallback(
    (session: Session): void => {
      setHighlighted(-1)
      setSelectedId(null)
      setQuery("")
      onSwitch(session.id)
    },
    [onSwitch],
  )

  const handleKeyDown = useCallback(
    (event: React.KeyboardEvent<HTMLInputElement>): void => {
      if (event.key === "ArrowDown") {
        event.preventDefault()
        setHighlighted((prev) =>
          prev < flatRows.length - 1 ? prev + 1 : prev,
        )
        return
      }
      if (event.key === "ArrowUp") {
        event.preventDefault()
        setHighlighted((prev) => (prev > 0 ? prev - 1 : -1))
        return
      }
      if (event.key === "Enter" && highlighted >= 0) {
        event.preventDefault()
        const target = flatRows[highlighted]
        if (target !== undefined) {
          handleSwitch(target)
        }
        return
      }
      if (event.key === "Escape") {
        onClose()
      }
    },
    [flatRows, highlighted, handleSwitch, onClose],
  )

  if (!open) {
    return null
  }

  const modeLabel = mode === "current" ? "current project" : "all projects"

  return (
    <Modal open={open} onClose={onClose}>
      <div className="flex flex-col gap-4">
        <div className="flex items-center justify-between border-b border-terminal-border px-4 py-3">
          <span className="font-mono font-semibold text-terminal-text">
            session switcher
          </span>
          <button
            type="button"
            onClick={() => setMode(mode === "current" ? "all" : "current")}
            className={cn(
              "flex items-center gap-1.5 rounded border px-2.5 py-0.5 text-[10px] font-mono transition-colors",
              mode === "all"
                ? "border-terminal-accent/40 bg-terminal-accent/5 text-terminal-accent"
                : "border-terminal-border hover:bg-terminal-surface/40",
            )}
            aria-label="Toggle all projects"
          >
            {mode === "all" ? "● " : ""}all projects (ctrl+a)
          </button>
          <button
            type="button"
            onClick={onClose}
            className="ml-auto -mx-1.5 -my-1.5 p-1.5 text-terminal-muted hover:text-terminal-text"
            aria-label="Close dialog"
          >
            <X size={14} strokeWidth={2} />
          </button>
        </div>

        <div className="relative px-4">
          <Search size={14} className="absolute left-3 top-1/2 -translate-y-1/2 text-terminal-muted shrink-0" />
          <input
            ref={inputRef}
            value={query}
            onChange={(event): void => setQuery(event.target.value)}
            onKeyDown={handleKeyDown}
            className="flex w-full pl-9 pr-3 py-1.5 rounded border border-terminal-border bg-terminal-bg font-mono text-sm text-terminal-text placeholder-terminal-muted focus:outline-none focus:ring-1 focus:ring-terminal-accent"
            placeholder="search sessions…"
            aria-label="Search sessions"
          />
        </div>

        <div className="flex-1 min-w-0 overflow-y-auto px-2 space-y-1">
          {flatRows.length === 0 ? (
            <div className="px-4 py-6 text-center text-[11px] font-mono text-terminal-muted">
              no sessions
            </div>
          ) : (
            ["today", "yesterday", "older"].map((key) => {
              const bucket = groupedByKey.get(key)
              if (!bucket || bucket.length === 0) {
                return null
              }
              return (
                <section key={key} className="px-2">
                  <span
                    className="block px-3 py-1.5 text-[9px] font-mono text-terminal-muted uppercase tracking-wider"
                  >
                    {key.charAt(0).toUpperCase() + key.slice(1)}
                  </span>
                  {bucket.map((session) => {
                    const projectName = projectBasename(
                      projects,
                      session.project_id,
                    )
                    const active = isActive(session)
                    const rowIndex = flatRows.indexOf(session)
                    return (
                      <button
                        key={session.id}
                        type="button"
                        onClick={() => handleSwitch(session)}
                        className={cn(
                          "flex w-full cursor-pointer items-center gap-2 rounded border border-transparent px-3 py-2 text-left transition-colors",
                          active
                            ? "bg-terminal-accent/5 text-terminal-accent"
                            : highlighted === rowIndex
                              ? "bg-terminal-surface/40 text-terminal-text"
                              : "hover:bg-terminal-surface/40 hover:text-terminal-text",
                        )}
                      >
                        {active && (
                          <span className="shrink-0 text-terminal-accent">●</span>
                        )}
                        {!active && isSelected(session) && (
                          <span className="shrink-0 text-terminal-muted">◯</span>
                        )}
                        {!active && !isSelected(session) && (
                          <span className="shrink-0 w-1.5 h-1.5 rounded-full bg-transparent ring-1 ring-terminal-border/50" />
                        )}
                        <div className="flex flex-col gap-0.5">
                          <span className="font-mono text-sm text-terminal-text truncate">
                            {session.title ?? "(untitled)"}
                          </span>
                          <span className="text-[10px] font-mono text-terminal-muted truncate max-w-[220px]">
                            {session.id}
                          </span>
                        </div>
                        {mode === "all" && (
                          <span
                            className="shrink-0 flex items-center gap-1 rounded border border-terminal-border/40 px-1.5 py-0.5 text-[9px] font-mono text-terminal-muted"
                            title={projectName}
                          >
                            {projectName}
                          </span>
                        )}
                        <span
                          className="ml-auto shrink-0 text-[10px] font-mono text-terminal-muted"
                        >
                          {session.status === SessionStatus.Running
                            ? "running"
                            : "idle"}
                        </span>
                      </button>
                    )
                  })}
                </section>
              )
            })
          )}
        </div>

        <div className="border-t border-terminal-border px-4 py-3 flex items-center justify-between text-[10px] font-mono text-terminal-muted">
          <span>
            {modeLabel} · {flatRows.length} session{flatRows.length === 1 ? "" : "s"}
          </span>
          <div className="flex items-center gap-2">
            <Button
              variant="ghost"
              size="sm"
              disabled={selectedId === null}
              onClick={() => {
                if (selectedId === null) {
                  return
                }
                const session = sessions.find((s) => s.id === selectedId)
                if (session) {
                  onDelete(selectedId)
                }
              }}
            >
              delete (ctrl+d)
            </Button>
            <Button
              variant="ghost"
              size="sm"
              disabled={selectedId === null}
              onClick={() => {
                if (selectedId === null) {
                  return
                }
                const session = sessions.find((s) => s.id === selectedId)
                if (session) {
                  onRename(selectedId, session.title ?? "(untitled)")
                }
              }}
            >
              rename (ctrl+r)
            </Button>
            <button
              type="button"
              onClick={() => setMode(mode === "current" ? "all" : "current")}
              className="flex items-center gap-1 rounded border border-terminal-border px-2 py-1 hover:bg-terminal-surface/40"
            >
              {mode === "all" ? "● " : ""}all projects (ctrl+a)
            </button>
          </div>
        </div>
      </div>
    </Modal>
  )
}
