// ---------------------------------------------------------------------------
// SubagentDrawer — slide-out, view-only inspector for child subagent
// sessions.
//
// The transcript can be observed but the drawer deliberately contains no
// input textarea or send controls: direct user input belongs strictly to the
// parent session.
// ---------------------------------------------------------------------------

import { useMemo } from "react"
import { AlertTriangle, X } from "lucide-react"
import { cn } from "@/components/ui"
import { Badge } from "@/components/ui/Badge"
import { ThinkingAccordion } from "@/components/chat/ThinkingAccordion"
import { ToolCard } from "@/components/chat/ToolCard"
import { Role, SessionStatus } from "@/types"
import type { BadgeProps } from "@/components/ui"
import type { Session, SessionId } from "@/types"

interface SubagentDrawerProps {
  session: Session | null
  open: boolean
  onClose: () => void
  /** Child subagent sessions currently marked interrupted (red badge). */
  interruptedIds: SessionId[]
}

function statusVariant(status: SessionStatus): BadgeProps["variant"] {
  switch (status) {
    case SessionStatus.Running:
      return "running"
    case SessionStatus.Completed:
      return "completed"
    case SessionStatus.Faulted:
      return "failed"
    case SessionStatus.Idle:
      return "idle"
  }
}

export function SubagentDrawer({
  session,
  open,
  onClose,
  interruptedIds,
}: SubagentDrawerProps): JSX.Element {
  const assistantMessages = useMemo(
    () => (session?.messages ?? []).filter((message) => message.role === Role.Assistant),
    [session?.messages],
  )

  const task = useMemo(
    () =>
      (session?.messages.find((message) => message.role === Role.User)?.content ??
        "(no task recorded)"),
    [session?.messages],
  )

  return (
    <div className="fixed inset-0 z-50 flex">
      {/* Backdrop overlay — smooth fade, click to dismiss. */}
      <div
        className={cn(
          "absolute inset-0 bg-black/60 backdrop-blur-sm transition-opacity duration-300 ease-out",
          open ? "opacity-100" : "opacity-0 pointer-events-none",
        )}
        onClick={onClose}
      />

      {/* Slide-out drawer — smooth translate transition, off-screen when closed. */}
      <aside
        className={cn(
          "fixed inset-y-0 right-0 z-10 flex h-full w-[480px] flex-col border-l border-terminal-border bg-terminal-surface shadow-2xl transition-transform duration-300 ease-out",
          open ? "translate-x-0" : "translate-x-full pointer-events-none",
        )}
        role="dialog"
        aria-modal={open}
        aria-label="Subagent inspector"
        aria-hidden={!open}
      >
        <div className="flex shrink-0 items-center justify-between border-b border-terminal-border px-4 py-3 bg-terminal-bg/40">
          <div className="flex flex-col gap-0.5">
            <span
              className="font-mono font-semibold text-terminal-text truncate max-w-[280px]"
              title={session?.title ?? ""}
            >
              {session?.title ?? "(untitled)"}
            </span>
            <span className="text-[10px] font-mono text-terminal-muted truncate max-w-[280px]">
              agent: {session?.agent}
            </span>
          </div>
          <div className="flex items-center gap-1.5">
            <span className="text-[10px] font-mono text-terminal-muted">parent session</span>
            <Badge
              variant={
                session !== null && interruptedIds.includes(session.id)
                  ? "interrupted"
                  : statusVariant(session?.status ?? SessionStatus.Idle)
              }
              size="sm"
            >
              {session !== null && interruptedIds.includes(session.id)
                ? "interrupted"
                : session?.status ?? "idle"}
            </Badge>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="-mr-1 p-1.5 text-terminal-muted hover:text-terminal-text"
            aria-label="Close inspector"
          >
            <X size={14} strokeWidth={2} />
          </button>
        </div>

        {/* View-only mode banner — no input controls anywhere in this drawer. */}
        <div className="flex items-center gap-2 border-b border-terminal-border/50 bg-terminal-surface/40 px-4 py-2">
          <AlertTriangle size={14} className="text-terminal-muted shrink-0" />
          <span className="text-[10px] font-mono text-terminal-muted">
            Viewing child subagent transcript (view-only mode)
          </span>
        </div>

        <div className="flex-1 min-w-0 overflow-y-auto scrollbar-thin p-4 space-y-4">
          {session === null ? (
            <p className="text-[11px] font-mono text-terminal-muted text-center py-12">
              no subagent selected
            </p>
          ) : (
            <>
              <section>
                <span
                  className="text-[10px] font-mono text-terminal-muted uppercase tracking-wider block mb-2"
                >
                  task
                </span>
                <p className="font-mono text-sm text-terminal-text whitespace-pre-wrap break-words">
                  {task}
                </p>
              </section>

              {assistantMessages.map((message, index) => {
                const isLast = index === assistantMessages.length - 1
                const hasThinking =
                  message.thinking !== null && message.thinking.length > 0

                return (
                  <section
                    key={message.id}
                    className="flex flex-col gap-3 border-b border-terminal-border/50 pb-3"
                  >
                    {hasThinking && (
                      <ThinkingAccordion
                        thinking={message.thinking}
                        streaming={false}
                        elapsedMs={0}
                        tokenCount={
                          message.token_usage?.reasoning_tokens ?? null
                        }
                        open
                      />
                    )}

                    {message.tool_calls.map((call) => {
                      const result =
                        message.tool_results.find((r) => r.call_id === call.id) ??
                        null
                      return (
                        <ToolCard
                          key={call.id}
                          call={call}
                          result={result}
                          status={
                            result === null
                              ? "running"
                              : result.is_error
                                ? "failed"
                                : "completed"
                          }
                          durationMs={null}
                        />
                      )
                    })}

                    {message.content.trim().length > 0 && (
                      <section className="pt-2 border-t border-terminal-border/40">
                        <span
                          className="text-[10px] font-mono text-terminal-muted uppercase tracking-wider block mb-1.5"
                        >
                          {isLast ? "completion output" : "output"}
                        </span>
                        <div className="rounded border border-terminal-border/30 bg-terminal-bg/40 p-2.5">
                          <p className="font-mono text-xs leading-relaxed text-terminal-text whitespace-pre-wrap break-words">
                            {message.content}
                          </p>
                        </div>
                      </section>
                    )}
                  </section>
                )
              })}

              {assistantMessages.length === 0 && (
                <div className="text-[11px] font-mono text-terminal-muted text-center py-12">
                  no transcript recorded yet
                </div>
              )}
            </>
          )}
        </div>

        <div className="border-t border-terminal-border px-4 py-2 text-right">
          <span className="text-[10px] font-mono text-terminal-muted">
            esc to close · view only
          </span>
        </div>
      </aside>
    </div>
  )
}
