// ---------------------------------------------------------------------------
// ChatView — main chat stream viewport + prompt input bar.
//
// - Auto-scrolls to the bottom on new streaming tokens while the user is at
//   the bottom; scrolling up pauses auto-scroll until the user returns.
// - Input textarea auto-resizes; Enter submits, Shift+Enter inserts a newline.
// - While generating, an [interrupt] button cancels the active turn.
// - Token usage counter, live latency and model indicator in the header.
// ---------------------------------------------------------------------------

import { useCallback, useEffect, useRef, useState } from "react"
import { Send, X } from "lucide-react"
import { Badge } from "@/components/ui/Badge"
import { Button } from "@/components/ui/Button"
import { MessageItem } from "./MessageItem"
import type {
  Message,
  Session,
  SessionId,
  SystemEvent,
  ToolCall,
  ToolResult,
  TokenUsage,
} from "@/types"
import { Role, SessionStatus } from "@/types"

interface ChatViewProps {
  session: Session | null
  connected: boolean
  model?: string | null
  sendMessage: (sessionId: SessionId, content: string) => void
  cancelSession: (sessionId: SessionId) => void
  subscribe: (sessionId: SessionId | null) => void
  onEvent: (
    listener: (event: SystemEvent) => void,
  ) => () => void
}

const AUTO_SCROLL_THRESHOLD = 60

interface ComposeState {
  id: string
  content: string
  thinking: string
  toolCalls: Record<
    string,
    { call: ToolCall; result: { output: string; is_error: boolean } | null; status: "running" | "completed" | "failed" }
  >
}

export function ChatView({
  session,
  connected,
  model,
  sendMessage,
  cancelSession,
  subscribe,
  onEvent,
}: ChatViewProps): JSX.Element {
  const containerRef = useRef<HTMLDivElement>(null)
  const textareaRef = useRef<HTMLTextAreaElement>(null)
  const formRef = useRef<HTMLFormElement>(null)
  const isAtBottomRef = useRef(true)

  const [messages, setMessages] = useState<Message[]>(session?.messages ?? [])
  const [draft, setDraft] = useState("")
  const [streaming, setStreaming] = useState(false)
  const [compose, setCompose] = useState<ComposeState | null>(null)
  const [startedAt, setStartedAt] = useState<number | null>(null)
  const [tokenUsage, setTokenUsage] = useState<TokenUsage | null>(null)
  const [error, setError] = useState<string | null>(null)

  // Resubscribe to the session's event stream whenever the session changes.
  useEffect(() => {
    subscribe(session?.id ?? null)
  }, [subscribe, session?.id])

  // Reset transient view state when the active session changes.
  useEffect(() => {
    setMessages(session?.messages ?? [])
    setCompose(null)
    setStreaming(false)
    setStartedAt(null)
    setTokenUsage(null)
    setError(null)
  }, [session?.id])

  // Dispatch live SystemEvent variants into local transcript state.
  useEffect(() => {
    const unsubscribe = onEvent((event): void => {
      switch (event.type) {
        case "thinking_delta": {
          setStreaming(true)
          setStartedAt(Date.now())
          setCompose((prev) => ({
            ...(prev ?? {
              id: event.message_id,
              content: "",
              thinking: "",
              toolCalls: {},
            }),
            thinking: (prev?.thinking ?? "") + event.delta,
          }))
          break
        }
        case "token_delta": {
          setStreaming(true)
          setStartedAt(Date.now())
          setCompose((prev) => ({
            ...(prev ?? {
              id: event.message_id,
              content: "",
              thinking: "",
              toolCalls: {},
            }),
            content: (prev?.content ?? "") + event.delta,
          }))
          break
        }
        case "tool_started": {
          setStreaming(true)
          setStartedAt(Date.now())
          setCompose((prev) => ({
            ...(prev ?? {
              id: event.message_id,
              content: "",
              thinking: "",
              toolCalls: {},
            }),
            toolCalls: {
              ...prev?.toolCalls,
              [event.call_id]: {
                call: {
                  id: event.call_id,
                  name: event.tool_name,
                  arguments: {},
                },
                result: null,
                status: "running",
              },
            },
          }))
          break
        }
        case "tool_completed": {
          setCompose((prev) => {
            if (prev === null) {
              return prev
            }
            const entry = prev.toolCalls[event.call_id]
            if (entry === undefined) {
              return prev
            }
            return {
              ...prev,
              toolCalls: {
                ...prev.toolCalls,
                [event.call_id]: {
                  ...entry,
                  status: event.is_error ? "failed" : "completed",
                  result: {
                    call_id: event.call_id,
                    output: "",
                    is_error: event.is_error,
                  },
                },
              },
            }
          })
          break
        }
        case "turn_completed": {
          if (session === null || event.session_id !== session.id) {
            break
          }
          setStreaming(false)
          break
        }
        case "step_progress": {
          if (session === null || event.session_id !== session.id) {
            break
          }
          setTokenUsage(event.token_usage)
          break
        }
        case "error_occurred": {
          if (
            event.session_id !== null &&
            session !== null &&
            event.session_id !== session.id
          ) {
            break
          }
          setStreaming(false)
          setError(event.message)
          break
        }
        default: {
          break
        }
      }
    })
    return unsubscribe
  }, [onEvent, session?.id, session])

  // Live latency is derived from `startedAt` directly in the render below.

  // Auto-scroll to the bottom on new content, unless the user scrolled up.
  const atBottom = useCallback((): boolean => {
    const container = containerRef.current
    if (container === null) {
      return true
    }
    return (
      container.scrollHeight - container.scrollTop - container.clientHeight <=
      AUTO_SCROLL_THRESHOLD
    )
  }, [])

  const onScroll = useCallback((): void => {
    isAtBottomRef.current = atBottom()
  }, [atBottom])

  useEffect(() => {
    if (!isAtBottomRef.current) {
      return
    }
    const container = containerRef.current
    if (container !== null) {
      container.scrollTop = container.scrollHeight
    }
  }, [messages, compose, streaming, error])

  // Auto-resize the input textarea as the user types.
  useEffect(() => {
    const textarea = textareaRef.current
    if (textarea === null) {
      return
    }
    textarea.style.height = "auto"
    textarea.style.height = `${textarea.scrollHeight}px`
  }, [draft])

  const handleInput = useCallback(
    (event: React.ChangeEvent<HTMLTextAreaElement>): void => {
      setDraft(event.target.value)
    },
    [],
  )

  const handleKeyDown = useCallback(
    (event: React.KeyboardEvent<HTMLTextAreaElement>): void => {
      if (event.key === "Enter" && !event.shiftKey) {
        event.preventDefault()
        formRef.current?.requestSubmit()
      }
    },
    [],
  )

  const handleCancel = useCallback((): void => {
    if (session === null) {
      return
    }
    cancelSession(session.id)
    setStreaming(false)
  }, [session, cancelSession])

  const handleSubmit = useCallback(
    (event: React.FormEvent<HTMLFormElement>): void => {
      event.preventDefault()
      if (session === null || !draft.trim() || streaming) {
        return
      }
      const content = draft.trim()
      const userMessage: Message = {
        id: crypto.randomUUID(),
        session_id: session.id,
        role: Role.User,
        content,
        tool_calls: [],
        tool_results: [],
        thinking: null,
        token_usage: null,
        created_at: new Date().toISOString(),
      }
      setMessages((prev) => [...prev, userMessage])
      setDraft("")
      setCompose({
        id: crypto.randomUUID(),
        content: "",
        thinking: "",
        toolCalls: {},
      })
      setStreaming(true)
      setStartedAt(Date.now())
      setError(null)
      sendMessage(session.id, content)
    },
    [session, draft, streaming, sendMessage],
  )

  // The in-progress assistant message, rendered at the end of the transcript.
  const assistantMessage: Message | null =
    compose === null || session === null
      ? null
      : {
          id: compose.id,
          session_id: session.id,
          role: Role.Assistant,
          content: compose.content,
          tool_calls: Object.values(compose.toolCalls).map((entry) => entry.call),
          tool_results: Object.values(compose.toolCalls)
            .map((entry) => entry.result)
            .filter((result): result is ToolResult => result !== null),
          thinking: compose.thinking || null,
          token_usage: tokenUsage ?? null,
          created_at: new Date().toISOString(),
        }

  const totalTokens = tokenUsage
    ? tokenUsage.input_tokens + tokenUsage.output_tokens
    : 0

  const latencyMs = streaming && startedAt !== null ? Date.now() - startedAt : null

  const overseerPokeFor = (message: Message): { action: string } | null => {
    if (message.role !== Role.System) {
      return null
    }
    if (/overseer/i.test(message.content)) {
      return { action: "onstop poke" }
    }
    return null
  }

  return (
    <div className="flex-1 min-w-0 flex flex-col">
      <header className="flex-shrink-0 flex items-center justify-between border-b border-terminal-border px-4 py-2 bg-terminal-bg/50 backdrop-blur-md">
        <div className="flex items-center gap-3">
          <span className="text-[11px] font-mono text-terminal-text">
            {session?.title ?? "session"}
          </span>
          <Badge
            variant={
              session?.status === SessionStatus.Running
                ? "running"
                : "idle"
            }
            size="sm"
          />
        </div>
        <div className="flex items-center gap-3 text-[10px] font-mono text-terminal-muted">
          <span>
            model: {model ?? "—"}
          </span>
          <span>
            tokens: {totalTokens > 0 ? totalTokens.toLocaleString() : "—"}
          </span>
          <span>
            latency: {latencyMs !== null ? `${latencyMs}ms` : "—"}
          </span>
        </div>
      </header>

      <div
        className="flex-1 min-w-0 overflow-y-auto p-4 space-y-4"
        ref={containerRef}
        onScroll={onScroll}
      >
        {messages.length === 0 && compose === null && !streaming && (
          <div className="flex flex-col items-center justify-center h-full text-terminal-muted py-12 font-mono text-[11px]">
            <span>no messages yet</span>
            <span className="mt-1 text-[10px]">send a message to start</span>
          </div>
        )}

        {messages.map((message) => (
          <MessageItem
            key={message.id}
            message={message}
            isStreaming={false}
            overseerPoke={overseerPokeFor(message)}
          />
        ))}

        {assistantMessage !== null && (
          <MessageItem
            key={assistantMessage.id}
            message={assistantMessage}
            isStreaming={streaming}
            overseerPoke={null}
          />
        )}

        {error !== null && (
          <div className="rounded border border-terminal-danger/40 bg-terminal-danger/10 p-3">
            <p className="text-[11px] font-mono text-terminal-danger">
              {error}
            </p>
          </div>
        )}
      </div>

      <form
        ref={formRef}
        onSubmit={handleSubmit}
        className="flex-shrink-0 flex items-end gap-2 border-t border-terminal-border px-4 py-3 bg-terminal-bg/80 backdrop-blur-md"
      >
        <textarea
          ref={textareaRef}
          value={draft}
          onChange={handleInput}
          onKeyDown={handleKeyDown}
          className="flex-1 shrink-0 min-h-[22px] max-h-[140px] font-mono text-sm text-terminal-text bg-transparent border-none focus:ring-0 resize-none placeholder-terminal-muted"
          placeholder="message…"
          rows={1}
          disabled={!connected || streaming}
        />
        {streaming ? (
          <Button
            variant="danger"
            size="sm"
            onClick={handleCancel}
            className="flex items-center gap-1.5"
          >
            <X size={14} />
            interrupt
          </Button>
        ) : (
          <Button
            variant="primary"
            size="sm"
            disabled={!draft.trim() || !connected}
            className="flex items-center gap-1.5"
          >
            <Send size={14} />
            send
          </Button>
        )}
      </form>
    </div>
  )
}
