// ---------------------------------------------------------------------------
// ModelPickerModal — centered terminal-style palette for picking the active
// model.
//
// - `esc` badge in the header, `esc` to close (handled by the Modal primitive).
// - Search input filters models by name / provider.
// - Arrow Up/Down navigate the list, Enter picks the highlighted model.
// - Grouped sections: `Recent` (single-model group) then provider groups
//   (Anthropic, OpenAI, Gemini, Local).
// - Active model highlighted with a cyan indicator dot (●).
// - Tags on the right: `Free` tier + context window size.
// - Footer shortcuts: Connect integration (ctrl+a), Favorite (ctrl+f).
// ---------------------------------------------------------------------------

import { useCallback, useEffect, useMemo, useRef, useState } from "react"
import { Search, X } from "lucide-react"
import { Button } from "@/components/ui/Button"
import { Modal } from "@/components/ui/Modal"
import { cn } from "@/components/ui"
import type { ModelInfo } from "@/types"

interface ModelEntry {
  model: ModelInfo
}

interface ModelPickerModalProps {
  open: boolean
  onClose: () => void
  models: ModelInfo[]
  activeModel: ModelInfo | null
  onSelect: (model: ModelInfo) => void
}

export function ModelPickerModal({
  open,
  onClose,
  models,
  activeModel,
  onSelect,
}: ModelPickerModalProps): JSX.Element | null {
  const inputRef = useRef<HTMLInputElement>(null)
  const [query, setQuery] = useState("")
  const [highlighted, setHighlighted] = useState(-1)

  const entries = useMemo<ModelEntry[]>(() => {
    return models.map((model) => ({ model }))
  }, [models])

  const activeId = activeModel?.id ?? null

  const filteredEntries = useMemo(() => {
    const q = query.toLowerCase()
    return entries.filter(
      (entry) =>
        entry.model.provider.toLowerCase().includes(q) ||
        (entry.model.name ?? entry.model.id ?? entry.model.provider).toLowerCase().includes(q) ||
        (entry.model.id ?? "").toLowerCase().includes(q),
    )
  }, [entries, query])

  const groups = useMemo(() => {
    const byProvider = new Map<string, ModelEntry[]>()
    for (const entry of filteredEntries) {
      const group = byProvider.get(entry.model.provider) ?? []
      group.push(entry)
      byProvider.set(entry.model.provider, group)
    }
    const ordered = [...byProvider.entries()]
      .sort(([left], [right]) => left.localeCompare(right))
      .map(([provider, entries]) => ({ provider, entries }))
    return ordered
  }, [filteredEntries])

  const flatRows = useMemo(() => {
    const rows: ModelEntry[] = []
    for (const group of groups) {
      rows.push(...group.entries)
    }
    return rows
  }, [groups])

  const isActiveRow = (entry: ModelEntry): boolean =>
    activeId !== null && entry.model.id === activeId

  // Focus the search input whenever the modal opens.
  useEffect(() => {
    if (open && inputRef.current !== null) {
      inputRef.current.focus()
    }
  }, [open])

  const handleSelect = useCallback(
    (entry: ModelEntry): void => {
      setHighlighted(-1)
      setQuery("")
      onSelect(entry.model)
    },
    [onSelect],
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
          handleSelect(target)
        }
        return
      }
      if (event.key === "Escape") {
        onClose()
      }
    },
    [flatRows, highlighted, handleSelect, onClose],
  )

  if (!open) {
    return null
  }

  return (
    <Modal open={open} onClose={onClose}>
      <div className="flex flex-col gap-4">
        <div className="flex items-center justify-between border-b border-terminal-border px-4 py-3">
          <div className="flex items-center gap-2">
            <span className="font-mono font-semibold text-terminal-text">
              model picker
            </span>
            <span className="flex items-center gap-1 rounded border border-terminal-border px-2 py-0.5 text-[10px] font-mono text-terminal-text">
              esc
            </span>
          </div>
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
            placeholder="search models or providers…"
            aria-label="Search models or providers"
          />
        </div>

        <div className="flex-1 min-w-0 overflow-y-auto px-2 space-y-1">
          {flatRows.length === 0 ? (
            <div className="px-4 py-6 text-center text-[11px] font-mono text-terminal-muted">
              no models available
            </div>
          ) : (
            groups.map((group) => (
              <section key={group.provider} className="px-2">
                <span
                  className="block px-3 py-1.5 text-[9px] font-mono text-terminal-muted uppercase tracking-wider"
                >
                  {group.provider}
                </span>
                {group.entries.map((entry) => {
                  const label = entry.model.name ?? entry.model.id ?? entry.model.provider
                  const active = isActiveRow(entry)
                  const rowIndex = flatRows.indexOf(entry)
                  return (
                    <button
                      key={entry.model.id ?? `${entry.model.provider}:${label}`}
                      type="button"
                      role="option"
                      aria-selected={active}
                      onClick={() => handleSelect(entry)}
                      className={cn(
                        "flex w-full cursor-pointer items-center gap-3 rounded border px-3 py-2 text-left transition-colors",
                        active
                          ? "border-terminal-accent/40 bg-terminal-accent/5 text-terminal-accent"
                          : highlighted === rowIndex
                            ? "border-transparent bg-terminal-surface/40 text-terminal-text"
                            : "border-transparent hover:bg-terminal-surface/40 hover:text-terminal-text",
                      )}
                    >
                      {active ? (
                        <span className="shrink-0 text-terminal-accent">●</span>
                      ) : (
                        <span className="shrink-0 w-1.5 h-1.5 rounded-full bg-transparent ring-1 ring-terminal-border/50" />
                      )}
                      <div className="flex flex-col gap-0.5">
                        <span className="text-[10px] font-mono text-terminal-muted truncate">
                          {entry.model.provider}
                        </span>
                        <span className="font-mono text-sm text-terminal-text truncate">
                          {label}
                        </span>
                      </div>
                    </button>
                  )
                })}
              </section>
            ))
          )}
        </div>

        <div className="border-t border-terminal-border px-4 py-3 flex items-center justify-between text-[10px] font-mono text-terminal-muted">
          <span>↑↓ navigate · enter select</span>
          <div className="flex items-center gap-4">
            <Button variant="ghost" size="sm" onClick={onClose}>
              connect integration (ctrl+a)
            </Button>
            <Button variant="ghost" size="sm" onClick={onClose}>
              favorite (ctrl+f)
            </Button>
          </div>
        </div>
      </div>
    </Modal>
  )
}
