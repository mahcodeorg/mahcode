// ---------------------------------------------------------------------------
// ChatView — main chat stream viewport + prompt input bar.
//
// - Auto-scrolls to the bottom on new streaming tokens while the user is at
//   the bottom; scrolling up pauses auto-scroll until the user returns.
// - Commands starting with `/` are intercepted: /models /sessions /overseer
//   /summary /compact /clear /help.
// - Double-ESC cancellation and the [interrupt] button are handled by
//   useAbortWorkflow (see hooks/useAbortWorkflow.ts).
// - Token usage counter, live latency and model indicator in the header.
// ---------------------------------------------------------------------------

import { useCallback, useEffect, useState } from "react"
import { Badge } from "@/components/ui/Badge"
import { Button } from "@/components/ui/Button"
import { ChatInput } from "./ChatInput"
import { ChatTranscript } from "./ChatTranscript"
import { Toast } from "@/components/ui/Toast"
import { useAbortWorkflow } from "@/hooks/useAbortWorkflow"
import type {
  Message,
  Session,
  SessionId,
  SystemEvent,
  TokenUsage,
} from "@/types"
import type { ComposeState } from "./ChatTranscript"
import { Role, SessionStatus } from "@/types"

interface ChatViewProps {
  session: Session | null
  connected: boolean
  model?: string | null
  sendMessage: (sessionId: SessionId, content: string) => void
  subscribe: (sessionId: SessionId | null) => void
  onEvent: (
    listener: (event: SystemEvent) => void,
  ) => () => void
  /** Fired when the user types a slash command into the input. */
  onSlashCommand: (command: string) => void
  /** Fired when the turn is aborted (double-ESC or [interrupt]). */
  onAbort: () => void
  /** Fired when the user clicks [resume] after an abort. */
  onResume: () => void
  /** Whether a command modal is currently open (abort keys + input disabled). */
  hasOpenModal?: boolean
  /** Fired when the user clicks [Inspect Run] on an overseer poke. */
  onInspectRun?: (runId?: string) => void
  /** Id of the most recent overseer run, used to highlight on inspect. */
  latestOverseerRunId?: string | null
}

const KNOWN_COMMANDS = ["models", "sessions", "overseer", "summary", "compact", "clear", "help"]

export function ChatView({
  session,
  connected,
  model,
  sendMessage,
  subscribe,
  onEvent,
  onSlashCommand,
  onAbort,
  onResume,
  hasOpenModal = false,
  onInspectRun,
  latestOverseerRunId = null,
}: ChatViewProps): JSX.Element {
  const [messages, setMessages] = useState<Message[]>(session?.messages ?? [])
  const [draft, setDraft] = useState("")
  const [streaming, setStreaming] = useState(false)
  const [compose, setCompose] = useState<ComposeState | null>(null)
  const [startedAt, setStartedAt] = useState<number | null>(null)
  const [tokenUsage, setTokenUsage] = useState<TokenUsage | null>(null)
  const [error, setError] = useState<string | null>(null)

  // Toast notifications (slash command feedback, errors).
  const [toasts, setToasts] = useState<{ id: string; message: string; variant: "info" | "error" }[]>([])

  const dismissToast = useCallback((id: string): void => {
    setToasts((prev) => prev.filter((toast) => toast.id !== id))
  }, [])

  const addToast = useCallback(
    (message: string, variant: "info" | "error" = "info"): void => {
      const id = crypto.randomUUID()
      setToasts((prev) => [...prev, { id, message, variant }])
    },
    [],
  )

  const { abortWarning, aborted, setAborted, handleResume } = useAbortWorkflow({
    onAbort,
    onResume,
    hasOpenModal,
  })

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
            ...(prev ?? { id: event.message_id, content: "", thinking: "", toolCalls: {} }),
            thinking: (prev?.thinking ?? "") + event.delta,
          }))
          break
        }
        case "token_delta": {
          setStreaming(true)
          setStartedAt(Date.now())
          setCompose((prev) => ({
            ...(prev ?? { id: event.message_id, content: "", thinking: "", toolCalls: {} }),
            content: (prev?.content ?? "") + event.delta,
          }))
          break
        }
        case "tool_started": {
          setStreaming(true)
          setStartedAt(Date.now())
          setCompose((prev) => ({
            ...(prev ?? { id: event.message_id, content: "", thinking: "", toolCalls: {} }),
            toolCalls: {
              ...prev?.toolCalls,
              [event.call_id]: {
                call: { id: event.call_id, name: event.tool_name, arguments: {} },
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
                  result: { call_id: event.call_id, output: "", is_error: event.is_error },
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

  const handleInput = useCallback(
    (event: React.ChangeEvent<HTMLTextAreaElement>): void => {
      setDraft(event.target.value)
    },
    [],
  )

  const handleCancel = useCallback((): void => {
    if (session === null) {
      return
    }
    setStreaming(false)
    setAborted(true)
    onAbort()
  }, [session, setAborted, onAbort])

  const handleSubmit = useCallback(
    (event: React.FormEvent<HTMLFormElement>): void => {
      event.preventDefault()
      if (session === null || !draft.trim() || streaming) {
        return
      }
      const content = draft.trim()

      // Slash commands are intercepted and never sent as messages.
      const command = content.match(/^\/([a-z]+)/i)?.[1]?.toLowerCase()
      if (command !== undefined) {
        setDraft("")
        if (!KNOWN_COMMANDS.includes(command)) {
          addToast(`unknown command: /${command}`, "error")
          return
        }
        if (command === "summary") {
          addToast("summarizing current session… (simulation)")
          return
        }
        if (command === "compact") {
          addToast("compaction cycle triggered (simulation)")
          return
        }
        if (command === "clear") {
          addToast("input cleared")
          return
        }
        onSlashCommand(content)
        return
      }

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
      setCompose({ id: crypto.randomUUID(), content: "", thinking: "", toolCalls: {} })
      setStreaming(true)
      setStartedAt(Date.now())
      setError(null)
      sendMessage(session.id, content)
    },
    [session, draft, streaming, sendMessage, onSlashCommand, addToast],
  )

  const totalTokens = tokenUsage ? tokenUsage.input_tokens + tokenUsage.output_tokens : 0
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
          {aborted && <Badge variant="interrupted" size="sm">interrupted</Badge>}
          <span className="text-[11px] font-mono text-terminal-text">
            {session?.title ?? "session"}
          </span>
          <Badge
            variant={session?.status === SessionStatus.Running ? "running" : "idle"}
            size="sm"
          />
          {aborted && (
            <Button variant="outline" size="sm" onClick={handleResume} className="flex items-center gap-1">
              resume
            </Button>
          )}
        </div>
        <div className="flex items-center gap-3 text-[10px] font-mono text-terminal-muted">
          <span>model: {model ?? "—"}</span>
          <span>tokens: {totalTokens > 0 ? totalTokens.toLocaleString() : "—"}</span>
          <span>latency: {latencyMs !== null ? `${latencyMs}ms` : "—"}</span>
        </div>
      </header>

      {abortWarning && (
        <div className="fixed top-4 left-1/2 -translate-x-1/2 z-50 flex items-center gap-2 px-3 py-1.5 rounded border border-terminal-danger/50 bg-terminal-danger/10 text-[10px] font-mono font-medium text-terminal-danger animate-pulse" role="status" aria-live="polite">
          press esc again to abort
        </div>
      )}

      <ChatTranscript
        messages={messages}
        compose={compose}
        session={session}
        streaming={streaming}
        error={error}
        tokenUsage={tokenUsage}
        overseerPokeFor={overseerPokeFor}
        onInspectRun={onInspectRun}
        latestOverseerRunId={latestOverseerRunId}
      />

      <div className="fixed top-4 right-4 z-50 flex flex-col gap-2 pointer-events-none">
        {toasts.map((toast) => (
          <Toast
            key={toast.id}
            id={toast.id}
            message={toast.message}
            variant={toast.variant}
            onDismiss={dismissToast}
          />
        ))}
      </div>

      <ChatInput
        draft={draft}
        onChange={handleInput}
        onSubmit={handleSubmit}
        onCancel={handleCancel}
        connected={connected}
        streaming={streaming}
      />
    </div>
  )
}
