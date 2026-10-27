// ---------------------------------------------------------------------------
// QuestionModal — interactive modal rendered when the `question` tool calls
// for user input.
//
// - Single or multi-select option list with keyboard selection.
// - Optional custom write-in input (its text is included on submit).
// - Submit / Skip footer buttons.
// ---------------------------------------------------------------------------

import { useCallback, useEffect, useState } from "react"
import { ChevronDown, X } from "lucide-react"
import { Button } from "@/components/ui/Button"
import { Modal } from "@/components/ui/Modal"
import { cn } from "@/components/ui"
import type { QuestionPayload } from "@/types"

interface QuestionModalProps {
  open: boolean
  onClose: () => void
  payload: QuestionPayload
  onSubmit: (answers: string[]) => void
  onSkip: () => void
}

export function QuestionModal({
  open,
  onClose,
  payload,
  onSubmit,
  onSkip,
}: QuestionModalProps): JSX.Element | null {
  const [highlighted, setHighlighted] = useState(-1)
  const [answers, setAnswers] = useState<Set<string>>(new Set())
  const [writeIn, setWriteIn] = useState("")

  const toggleOption = useCallback(
    (option: string): void => {
      setAnswers((prev) => {
        const next = new Set(prev)
        if (next.has(option)) {
          next.delete(option)
          return next
        }
        if (!payload.multiSelect) {
          next.clear()
        }
        next.add(option)
        return next
      })
    },
    [payload.multiSelect],
  )

  const submitAnswers = useCallback((): void => {
    const selected = payload.options.filter((option) => answers.has(option))
    const final =
      writeIn.trim().length > 0 ? [...selected, writeIn.trim()] : selected
    onSubmit(final)
  }, [answers, writeIn, payload.options, onSubmit])

  // Highlight the first option when the modal opens.
  useEffect(() => {
    if (open) {
      setHighlighted(payload.options.length > 0 ? 0 : -1)
    }
  }, [open, payload.options.length])

  const handleKeyDown = useCallback(
    (event: React.KeyboardEvent): void => {
      if (event.key === "ArrowDown") {
        event.preventDefault()
        setHighlighted((prev) =>
          prev < payload.options.length - 1 ? prev + 1 : prev,
        )
        return
      }
      if (event.key === "ArrowUp") {
        event.preventDefault()
        setHighlighted((prev) => (prev > 0 ? prev - 1 : -1))
        return
      }
      if (event.key === " " && highlighted >= 0) {
        event.preventDefault()
        const option = payload.options[highlighted]
        if (option !== undefined) {
          toggleOption(option)
        }
        return
      }
      if (event.key === "Enter") {
        event.preventDefault()
        submitAnswers()
        return
      }
      if (event.key === "Escape") {
        onClose()
      }
    },
    [payload.options, highlighted, toggleOption, submitAnswers, onClose],
  )

  if (!open) {
    return null
  }

  return (
    <Modal open={open} onClose={onClose}>
      <div className="flex flex-col gap-4">
        <div className="flex items-center justify-between border-b border-terminal-border px-4 py-3">
          <span className="font-mono font-semibold text-terminal-text">
            question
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

        <div className="px-4">
          <p className="font-mono text-sm text-terminal-text whitespace-pre-wrap break-words">
            {payload.prompt}
          </p>
        </div>

        <div className="flex-1 min-w-0 overflow-y-auto px-2 space-y-1">
          {payload.options.length === 0 ? (
            <div className="px-4 py-6 text-center text-[11px] font-mono text-terminal-muted">
              no options available
            </div>
          ) : (
            payload.options.map((option, index) => {
              const selected = answers.has(option)
              const active = highlighted === index
              return (
                <button
                  key={option}
                  type="button"
                  role={payload.multiSelect ? "checkbox" : "radio"}
                  aria-checked={selected}
                  onClick={() => toggleOption(option)}
                  onKeyDown={handleKeyDown}
                  className={cn(
                    "flex w-full cursor-pointer items-center gap-3 rounded border px-3 py-2 text-left transition-colors",
                    active
                      ? "border-transparent bg-terminal-surface/40 text-terminal-text"
                      : "border-transparent hover:bg-terminal-surface/40 hover:text-terminal-text",
                  )}
                >
                  <span className="shrink-0 w-4 h-4 rounded border flex items-center justify-center text-[10px]">
                    {payload.multiSelect ? (
                      selected ? (
                        <span className="text-terminal-accent">✔</span>
                      ) : (
                        <span className="text-transparent" />
                      )
                    ) : selected ? (
                      <ChevronDown size={14} className="text-terminal-accent" />
                    ) : (
                      <span className="text-transparent" />
                    )}
                  </span>
                  <span className="flex-1 font-mono text-sm text-terminal-text truncate">
                    {option}
                  </span>
                </button>
              )
            })
          )}
          {payload.writeIn && (
            <div className="px-2 pt-1">
              <input
                value={writeIn}
                onChange={(event): void => setWriteIn(event.target.value)}
                onKeyDown={handleKeyDown}
                className="flex w-full bg-transparent border-none font-mono text-sm text-terminal-text placeholder-terminal-muted focus:outline-none focus:ring-0"
                placeholder="write in your own answer… (included on submit)"
                aria-label="Write in your own answer"
              />
            </div>
          )}
        </div>

        <div className="border-t border-terminal-border px-4 py-3 flex items-center justify-between text-[10px] font-mono text-terminal-muted">
          <span>
            {payload.multiSelect ? "space toggle · enter submit" : "enter select · esc skip"}
          </span>
          <div className="flex items-center gap-2">
            <Button variant="ghost" size="sm" onClick={onSkip}>
              skip
            </Button>
            <Button variant="primary" size="sm" onClick={submitAnswers}>
              submit
            </Button>
          </div>
        </div>
      </div>
    </Modal>
  )
}
