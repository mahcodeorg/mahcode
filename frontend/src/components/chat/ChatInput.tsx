// ---------------------------------------------------------------------------
// ChatInput — prompt input bar: auto-resizing textarea, send / interrupt.
// ---------------------------------------------------------------------------

import { useCallback, useEffect, useRef } from "react"
import { Send, X } from "lucide-react"
import { Button } from "@/components/ui/Button"

interface ChatInputProps {
  draft: string
  onChange: (event: React.ChangeEvent<HTMLTextAreaElement>) => void
  onSubmit: (event: React.FormEvent<HTMLFormElement>) => void
  onCancel: () => void
  connected: boolean
  streaming: boolean
}

export function ChatInput({
  draft,
  onChange,
  onSubmit,
  onCancel,
  connected,
  streaming,
}: ChatInputProps): JSX.Element {
  const textareaRef = useRef<HTMLTextAreaElement>(null)
  const formRef = useRef<HTMLFormElement>(null)

  const handleTextareaKeyDown = useCallback(
    (event: React.KeyboardEvent<HTMLTextAreaElement>): void => {
      if (event.key === "Enter" && !event.shiftKey) {
        event.preventDefault()
        formRef.current?.requestSubmit()
      }
    },
    [],
  )

  // Auto-resize the input textarea as the user types.
  useEffect(() => {
    const textarea = textareaRef.current
    if (textarea === null) {
      return
    }
    textarea.style.height = "auto"
    textarea.style.height = `${textarea.scrollHeight}px`
  }, [draft])

  const disabled = !connected || streaming

  return (
    <form
      ref={formRef}
      onSubmit={onSubmit}
      className="flex-shrink-0 flex items-end gap-2 border-t border-terminal-border px-4 py-3 bg-terminal-bg/80 backdrop-blur-md"
    >
      <textarea
        ref={textareaRef}
        value={draft}
        onChange={(event): void => onChange(event)}
        onKeyDown={handleTextareaKeyDown}
        className="flex-1 shrink-0 min-h-[22px] max-h-[140px] font-mono text-sm text-terminal-text bg-transparent border-none focus:ring-0 resize-none placeholder-terminal-muted"
        placeholder="message…"
        rows={1}
        disabled={disabled}
      />
      {streaming ? (
        <Button
          variant="danger"
          size="sm"
          onClick={onCancel}
          className="flex items-center gap-1.5"
        >
          <X size={14} />
          interrupt
        </Button>
      ) : (
        <Button
          variant="primary"
          size="sm"
          disabled={!draft.trim() || disabled}
          className="flex items-center gap-1.5"
        >
          <Send size={14} />
          send
        </Button>
      )}
    </form>
  )
}
