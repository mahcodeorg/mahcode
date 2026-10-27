// ---------------------------------------------------------------------------
// ChatTranscript — rendered transcript: message list, in-progress assistant
// message, empty state and error banner.
// ---------------------------------------------------------------------------

import type { Message, Session, ToolCall, ToolResult, TokenUsage } from "@/types"
import { Role } from "@/types"
import { MessageItem } from "./MessageItem"

// ---------------------------------------------------------------------------
// State shape for an in-progress assistant message.
// ---------------------------------------------------------------------------

export interface ComposeState {
  id: string
  content: string
  thinking: string
  toolCalls: Record<
    string,
    { call: ToolCall; result: { output: string; is_error: boolean } | null; status: "running" | "completed" | "failed" }
  >
}

interface ChatTranscriptProps {
  messages: Message[]
  compose: ComposeState | null
  session: Session | null
  streaming: boolean
  error: string | null
  tokenUsage: TokenUsage | null
  overseerPokeFor: (message: Message) => { action: string } | null
  /** Fired when the user clicks [Inspect Run] on an overseer poke. */
  onInspectRun?: (runId?: string) => void
  /** Id of the most recent overseer run, used to highlight on inspect. */
  latestOverseerRunId?: string | null
}

export function ChatTranscript({
  messages,
  compose,
  session,
  streaming,
  error,
  tokenUsage,
  overseerPokeFor,
  onInspectRun,
  latestOverseerRunId = null,
}: ChatTranscriptProps): JSX.Element {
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

  return (
    <div className="flex-1 min-w-0 overflow-y-auto p-4 space-y-4">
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
          onInspectRun={
            latestOverseerRunId !== null
              ? (): void => onInspectRun?.(latestOverseerRunId)
              : onInspectRun
          }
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
        <div
          className="rounded border border-terminal-danger/40 bg-terminal-danger/10 p-3"
          role="status"
          aria-live="polite"
        >
          <p className="text-[11px] font-mono text-terminal-danger">{error}</p>
        </div>
      )}
    </div>
  )
}
