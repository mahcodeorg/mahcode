// ---------------------------------------------------------------------------
// MessageItem — a single transcript message in the main chat stream.
//
//   User messages   → clean dark bubble with user avatar.
//   Assistant       → optional ThinkingAccordion, rich Markdown via
//                      react-markdown + remark-gfm, inline ToolCards.
//   Overseer pokes  → system messages tagged with supervisor injection render
//                      with an amber border, `[Overseer: <action>]` badge and
//                      an [Inspect Run] action button.
// ---------------------------------------------------------------------------

import * as React from "react"
import ReactMarkdown from "react-markdown"
import remarkGfm from "remark-gfm"
import type { Components } from "react-markdown"
import { AlertTriangle, Terminal, User } from "lucide-react"
import { Badge } from "@/components/ui/Badge"
import { Button } from "@/components/ui/Button"
import { ThinkingAccordion } from "./ThinkingAccordion"
import { ToolCard } from "./ToolCard"
import type { Message, ToolCall, ToolResult } from "@/types"
import { Role } from "@/types"

interface ToolEntry {
  call: ToolCall
  result: ToolResult | null
  status: "running" | "completed" | "failed"
}

interface MessageItemProps {
  message: Message
  /** Whether the assistant turn is still streaming (applies to thinking + status). */
  isStreaming?: boolean
  /** Overseer supervisor injection, when this message is one. */
  overseerPoke: { action: string; recipe?: string } | null
  /** Precomputed tool entries (used for in-progress assistant messages). */
  toolEntries?: ToolEntry[]
  /** Fired when the user clicks [Inspect Run] on an overseer poke. */
  onInspectRun?: () => void
}

function overseerPokeFromMessage(message: Message): { action: string } | null {
  if (message.role !== Role.System) {
    return null
  }
  const tagged = message.content.match(/\[Overseer:\s*([^\]]+)\]/i)
  if (tagged) {
    return { action: tagged[1] ?? "" }
  }
  if (/overseer/i.test(message.content)) {
    return { action: "onstop poke" }
  }
  return null
}

// ---------------------------------------------------------------------------
// Markdown rendering
// ---------------------------------------------------------------------------

const MARKDOWN_COMPONENTS: Components = {
  pre: ({ children }): JSX.Element => {
    const nodes = Array.isArray(children) ? children : [children]
    const codeNode = nodes.find(
      (node): node is React.ReactElement & {
        props: { className?: string; children: unknown }
      } =>
        React.isValidElement(node) &&
        typeof (node as React.ReactElement).props.className === "string",
    )
    const className = codeNode?.props.className
    const value =
      typeof codeNode?.props.children === "string"
        ? codeNode.props.children
        : ""
    const language = className?.match(/language-([\w#+-]+)/)?.[1] ?? "plaintext"

    return (
      <div className="overflow-hidden border border-terminal-border rounded-lg bg-terminal-bg">
        <div className="flex items-center gap-2 px-3 py-1.5 border-b border-terminal-border/50 bg-terminal-surface/40 text-[10px] font-mono text-terminal-muted uppercase tracking-tighter">
          <span className="text-terminal-accent">{language}</span>
        </div>
        <pre className="p-3 overflow-x-auto font-mono text-xs text-terminal-text">
          <code className={className}>{value}</code>
        </pre>
      </div>
    )
  },
}

// ---------------------------------------------------------------------------
// User message
// ---------------------------------------------------------------------------

function UserMessage({ message }: { message: Message }): JSX.Element {
  return (
    <div className="flex w-full flex-col gap-2">
      <div className="flex items-start gap-3">
        <div className="shrink-0">
          <User size={17} className="text-terminal-muted" />
        </div>
        <div className="flex-1 border border-terminal-border bg-terminal-surface/60 rounded-lg p-3">
          <div className="font-mono text-sm leading-relaxed text-terminal-text whitespace-pre-wrap break-words">
            {message.content}
          </div>
        </div>
      </div>
      <div className="text-[10px] font-mono text-terminal-muted">
        {new Date(message.created_at).toLocaleTimeString([], {
          hour: "2-digit",
          minute: "2-digit",
        })}
      </div>
    </div>
  )
}

// ---------------------------------------------------------------------------
// Assistant message
// ---------------------------------------------------------------------------

function AssistantMessage({
  message,
  isStreaming = false,
  toolEntries,
}: {
  message: Message
  isStreaming?: boolean
  toolEntries?: ToolEntry[]
}): JSX.Element {
  const entries: ToolEntry[] =
    toolEntries ??
    message.tool_calls.map((call): ToolEntry => {
      const result = message.tool_results.find((r) => r.call_id === call.id)
      return {
        call,
        result: result ?? null,
        status: result
          ? result.is_error
            ? "failed"
            : "completed"
          : "running",
      }
    })

  return (
    <div className="flex w-full flex-col gap-2">
      <div className="flex items-start gap-3">
        <div className="shrink-0">
          <Terminal size={17} className="text-terminal-accent" />
        </div>
        <div className="flex-1">
          <div className="flex items-center gap-2">
            <span className="text-[10px] font-mono text-terminal-muted uppercase tracking-tighter">
              assistant
            </span>
            {isStreaming && (
              <Badge variant="running" size="sm">
                streaming
              </Badge>
            )}
          </div>
          {message.thinking && (
            <ThinkingAccordion
              thinking={message.thinking}
              streaming={isStreaming}
              elapsedMs={0}
              tokenCount={null}
            />
          )}
          <ReactMarkdown
            remarkPlugins={[remarkGfm]}
            components={MARKDOWN_COMPONENTS as never}
          >
            {message.content || "—"}
          </ReactMarkdown>
          {entries.length > 0 && (
            <div className="flex flex-col gap-2 pt-2">
              {entries.map((entry) => (
                <ToolCard
                  key={entry.call.id}
                  call={entry.call}
                  result={entry.result}
                  status={entry.status}
                  durationMs={null}
                />
              ))}
            </div>
          )}
          <div className="text-[10px] font-mono text-terminal-muted">
            {new Date(message.created_at).toLocaleTimeString([], {
              hour: "2-digit",
              minute: "2-digit",
            })}
          </div>
        </div>
      </div>
    </div>
  )
}

// ---------------------------------------------------------------------------
// Overseer poke wrapper
// ---------------------------------------------------------------------------

function OverseerPoke({
  poke,
  children,
  onInspectRun,
}: {
  poke: { action: string; recipe?: string }
  children: JSX.Element
  onInspectRun?: () => void
}): JSX.Element {
  return (
    <section
      className="flex w-full flex-col overflow-hidden border border-amber-500/30 bg-amber-500/5 rounded-lg"
    >
      <div className="flex items-center justify-between gap-2 px-3 py-2 border-b border-amber-500/30 bg-amber-500/10">
        <span className="flex items-center gap-1.5 rounded-full border border-amber-500/30 bg-amber-500/10 px-2 py-0.5 text-[10px] font-mono text-amber-400">
          <AlertTriangle size={12} />
          overseer: {poke.action}
        </span>
        <Button variant="outline" size="sm" onClick={onInspectRun}>
          inspect run
        </Button>
      </div>
      <div className="p-3">{children}</div>
    </section>
  )
}

// ---------------------------------------------------------------------------
// MessageItem
// ---------------------------------------------------------------------------

export function MessageItem({
  message,
  isStreaming = false,
  overseerPoke: poke,
  toolEntries,
  onInspectRun,
}: MessageItemProps): JSX.Element {
  const resolvedPoke =
    poke ?? overseerPokeFromMessage(message)

  const renderBody = (): JSX.Element => {
    if (message.role === Role.Assistant) {
      return (
        <AssistantMessage
          message={message}
          isStreaming={isStreaming}
          toolEntries={toolEntries}
        />
      )
    }
    return <UserMessage message={message} />
  }

  const body = renderBody()

  if (!resolvedPoke) {
    return body
  }

  return (
    <OverseerPoke poke={resolvedPoke} onInspectRun={onInspectRun}>
      {body}
    </OverseerPoke>
  )
}
