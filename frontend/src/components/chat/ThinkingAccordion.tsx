// ---------------------------------------------------------------------------
// ThinkingAccordion — live Chain-of-Thought trace for assistant messages.
//
// Streaming:   spinner + "Thinking… (4.2s)" with the partial trace below.
// Concluded:   collapsible header "Thought for 6s · 1,240 tokens"
//              that expands into a subtle mono-styled trace.
// ---------------------------------------------------------------------------

import { useEffect, useRef, useState } from "react"
import {
  ChevronDown,
  ChevronUp,
  Clock,
  Loader2,
} from "lucide-react"
import { cn } from "@/components/ui"

interface ThinkingAccordionProps {
  /** Current Chain-of-Thought text (null when no thinking for this message). */
  thinking: string | null
  /** Whether the assistant turn is still streaming. */
  streaming: boolean
  /** Elapsed milliseconds (final value when not streaming). */
  elapsedMs: number
  /** Reasoning token count, when available. */
  tokenCount: number | null
  /** Whether the trace panel is expanded. */
  open?: boolean
  /** Fired when the user toggles the panel. */
  onToggle?: () => void
}

function formatElapsed(ms: number): string {
  const seconds = ms / 1000
  if (seconds < 60) {
    return `${seconds.toFixed(1)}s`
  }
  const minutes = Math.floor(seconds / 60)
  const remaining = Math.floor(seconds % 60)
  return `${minutes}m ${remaining}s`
}

export function ThinkingAccordion({
  thinking,
  streaming,
  elapsedMs,
  tokenCount,
  open = false,
  onToggle,
}: ThinkingAccordionProps): JSX.Element {
  const [isOpen, setIsOpen] = useState(open)
  const startedAtRef = useRef<number | null>(null)
  const [elapsed, setElapsed] = useState(elapsedMs)

  useEffect(() => {
    if (streaming && startedAtRef.current === null) {
      startedAtRef.current = Date.now()
    }
    if (!streaming) {
      startedAtRef.current = null
    }
  }, [streaming])

  useEffect(() => {
    let timer: ReturnType<typeof setInterval> | null = null
    if (streaming && startedAtRef.current !== null) {
      setElapsed(elapsedMs)
      timer = setInterval(
        (): void => setElapsed(Date.now() - startedAtRef.current!),
        100,
      )
    } else if (!streaming) {
      setElapsed(elapsedMs)
    }
    return (): void => {
      if (timer !== null) {
        clearInterval(timer)
      }
    }
  }, [streaming, elapsedMs])

  const handleToggle = (): void => {
    const next = !isOpen
    setIsOpen(next)
    onToggle?.()
  }

  const hasTrace = thinking !== null && thinking.length > 0
  const showTrace = isOpen || streaming

  const headerLabel = streaming
    ? `Thinking… (${formatElapsed(elapsed)})`
    : elapsed > 0
      ? `Thought for ${formatElapsed(elapsed)}`
      : "Thinking trace"

  return (
    <section
      className={cn(
        "flex w-full flex-col gap-2 overflow-hidden border border-terminal-border rounded-lg",
        streaming
          ? "bg-terminal-surface/30 border-terminal-accent/40"
          : "bg-terminal-bg/20",
      )}
    >
      <button
        type="button"
        onClick={handleToggle}
        className="flex w-full cursor-pointer items-center gap-2 px-3 py-2 text-left select-none"
        aria-expanded={isOpen}
        aria-label={isOpen ? "Collapse thinking trace" : "Expand thinking trace"}
      >
        {streaming ? (
          <>
            <Loader2 className="w-3 h-3 text-terminal-accent animate-spin" />
            <span className="text-[11px] font-mono text-terminal-accent">
              Thinking…
            </span>
            <span className="ml-auto text-[11px] font-mono text-terminal-muted">
              ({formatElapsed(elapsed)})
            </span>
          </>
        ) : (
          <>
            <Clock className="w-3 h-3 text-terminal-muted" />
            <span className="text-[11px] font-mono text-terminal-text">
              {headerLabel}
            </span>
            {tokenCount !== null && tokenCount > 0 && (
              <span className="text-[11px] font-mono text-terminal-muted">
                · {tokenCount.toLocaleString()} tokens
              </span>
            )}
            <span className="ml-auto text-[11px] font-mono text-terminal-muted">
              {isOpen ? "collapse" : "expand"}
            </span>
            {isOpen ? (
              <ChevronUp size={14} className="text-terminal-muted" />
            ) : (
              <ChevronDown size={14} className="text-terminal-muted" />
            )}
          </>
        )}
      </button>

      {showTrace && hasTrace && (
        <div className="flex w-full flex-col border-t border-terminal-border/40">
          <div className="px-3 py-2">
            <div className="font-mono text-xs leading-relaxed text-terminal-muted whitespace-pre-wrap break-words">
              {thinking}
            </div>
          </div>
        </div>
      )}
    </section>
  )
}
