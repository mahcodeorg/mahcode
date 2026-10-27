// ---------------------------------------------------------------------------
// Sidebar — right-hand telemetry panel.
//
// Section 1: context window & token metrics (gauge with color thresholds:
// green < 60%, yellow < 85%, red >= 85%, plus input/output/reasoning/cache
// breakdown).
// Section 2: active subagents panel — child sessions of the active session
// with status badges, elapsed duration, and an [inspect] button that opens
// the SubagentDrawer.
// Section 3: connected MCP server status chips.
// ---------------------------------------------------------------------------

import { useMemo } from "react"
import { Activity, Clock } from "lucide-react"
import { cn } from "@/components/ui"
import { Badge } from "@/components/ui/Badge"
import { Button } from "@/components/ui/Button"
import { Role, SessionStatus } from "@/types"
import type { BadgeProps } from "@/components/ui"
import type { Message, Session, SessionId } from "@/types"

// ---------------------------------------------------------------------------
// Formatting helpers
// ---------------------------------------------------------------------------

function formatElapsed(ms: number): string {
  const seconds = ms / 1000
  if (seconds < 60) {
    return `${seconds.toFixed(1)}s`
  }
  const minutes = Math.floor(seconds / 60)
  const remaining = Math.floor(seconds % 60)
  return `${minutes}m ${remaining}s`
}

function statusLabel(status: SessionStatus): string {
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

// ---------------------------------------------------------------------------
// Token roll-up
// ---------------------------------------------------------------------------

/** Display reference context window; the server does not publish a live limit. */
const CONTEXT_WINDOW = 128_000

interface TokenTotals {
  total: number
  input: number
  output: number
  reasoning: number
  cacheRead: number
  cacheWrite: number
}

function tokenTotals(messages: Message[]): TokenTotals {
  return messages.reduce(
    (acc, message): TokenTotals => {
      const usage = message.token_usage
      if (usage === null) {
        return acc
      }
      return {
        total: acc.total + usage.input_tokens + usage.output_tokens,
        input: acc.input + usage.input_tokens,
        output: acc.output + usage.output_tokens,
        reasoning: acc.reasoning + usage.reasoning_tokens,
        cacheRead: acc.cacheRead + usage.cache_read_tokens,
        cacheWrite: acc.cacheWrite + usage.cache_write_tokens,
      }
    },
    { total: 0, input: 0, output: 0, reasoning: 0, cacheRead: 0, cacheWrite: 0 },
  )
}

function gaugeColor(percent: number): string {
  if (percent < 60) {
    return "bg-green-500/60"
  }
  if (percent < 85) {
    return "bg-amber-500/60"
  }
  return "bg-red-500/60"
}

// ---------------------------------------------------------------------------
// Subagent card
// ---------------------------------------------------------------------------

interface SubagentCardProps {
  session: Session
  selected: boolean
  activeTool: string | null
  interrupted: boolean
  onSelect: (sessionId: SessionId) => void
}

function SubagentCard({
  session,
  selected,
  activeTool,
  interrupted,
  onSelect,
}: SubagentCardProps): JSX.Element {
  const startedAt = new Date(session.created_at).getTime()
  const endedAt =
    session.status === SessionStatus.Running
      ? Date.now()
      : new Date(session.updated_at).getTime()
  const elapsed = Math.max(0, endedAt - startedAt)

  const userMessage = (session.messages ?? []).find(
    (message) => message.role === Role.User,
  )
  const task = userMessage?.content ?? "(no task recorded)"
  const truncated = task.length > 60 ? `${task.slice(0, 57)}…` : task

  const isRunning = session.status === SessionStatus.Running

  return (
    <section
      className={cn(
        "flex flex-col overflow-hidden border rounded-lg p-3",
        interrupted
          ? "border-terminal-danger/40 bg-terminal-danger/5"
          : isRunning
            ? "border-terminal-accent/40 bg-terminal-surface/40"
            : "border-terminal-border bg-terminal-bg/20",
      )}
    >
      <div className="flex items-center justify-between gap-2 px-3 py-2">
        <div className="flex items-center gap-2">
          <Badge
            variant={interrupted ? "interrupted" : statusVariant(session.status)}
            size="sm"
          >
            {interrupted ? "interrupted" : statusLabel(session.status)}
          </Badge>
          <Badge variant="subagent" size="sm">{session.agent}</Badge>
        </div>
        {activeTool !== null && isRunning ? (
          <span
            className="flex items-center gap-1 px-2 py-0.5 rounded border border-terminal-accent/40 bg-terminal-accent/10 text-[9px] font-mono text-terminal-accent animate-pulse"
          >
            <Activity className="w-2.5 h-2.5" /> {activeTool}
          </span>
        ) : null}
      </div>

      <p className="line-clamp-2 px-3 text-[11px] font-mono text-terminal-text">
        {truncated}
      </p>

      <div className="flex items-center justify-between gap-2 px-3 py-2 border-t border-terminal-border/40 bg-terminal-surface/40">
        <span className="text-[10px] font-mono text-terminal-muted">
          <Clock size={12} className="mr-1.5" />
          {formatElapsed(elapsed)}
        </span>
        <Button
          variant="ghost"
          size="sm"
          disabled={selected}
          onClick={(): void => onSelect(session.id)}
          className="text-[10px] px-2 py-1"
        >
          {selected ? "viewing" : "inspect"}
        </Button>
      </div>
    </section>
  )
}

// ---------------------------------------------------------------------------
// Sidebar
// ---------------------------------------------------------------------------

interface SidebarProps {
  session: Session | null
  subagents: Session[]
  selectedSubagentSessionId: SessionId | null
  activeToolBySubagent: Record<SessionId, string | null>
  interruptedIds: SessionId[]
  onSelectSubagent: (sessionId: SessionId | null) => void
  collapsed: boolean
  onToggleCollapse: () => void
  connected: boolean
}

export function Sidebar({
  session,
  subagents,
  selectedSubagentSessionId,
  activeToolBySubagent,
  interruptedIds,
  onSelectSubagent,
  collapsed,
  onToggleCollapse,
  connected,
}: SidebarProps): JSX.Element {
  const totals = useMemo(
    () => tokenTotals(session?.messages ?? []),
    [session?.messages],
  )
  const percent =
    totals.total === 0 ? 0 : Math.min(100, Math.round((totals.total / CONTEXT_WINDOW) * 100))

  return (
    <aside
      className={cn(
        "flex-shrink-0 hidden md:flex flex-col border-l border-terminal-border bg-terminal-surface/50 transition-all duration-300",
        collapsed ? "w-0 overflow-hidden" : "w-64",
      )}
    >
      <div className="flex h-12 shrink-0 items-center justify-between border-b border-terminal-border bg-terminal-bg/40 px-3">
        <span className="text-[10px] font-mono font-semibold text-terminal-muted uppercase tracking-wider">
          telemetry
        </span>
        {!collapsed && (
          <Button
            variant="ghost"
            size="sm"
            onClick={onToggleCollapse}
            className="text-[10px] px-2 py-1"
            aria-label={collapsed ? "Expand telemetry sidebar" : "Collapse telemetry sidebar"}
            aria-expanded={!collapsed}
          >
            collapse
          </Button>
        )}
      </div>

      <div className="flex-1 overflow-y-auto scrollbar-thin p-4 space-y-4">
        {/* Section 1: context window & token metrics */}
        <section className="space-y-3">
          <div className="flex items-center justify-between px-3 py-2 border-b border-terminal-border/40 bg-terminal-surface/40">
            <span className="text-[10px] font-mono text-terminal-muted uppercase tracking-wider">
              context window
            </span>
            <span className={cn("text-[10px] font-mono font-semibold", gaugeColor(percent))}>
              {percent}%
            </span>
          </div>
          <div className="w-full h-2 rounded border border-terminal-border bg-terminal-bg">
            <div
              className={cn("h-full rounded transition-all duration-300", gaugeColor(percent))}
              style={{ width: `${percent}%` }}
            />
          </div>
          <dl className="grid grid-cols-2 gap-x-4 gap-y-2">
            <div className="flex flex-col gap-1">
              <dt className="text-[10px] font-mono text-terminal-muted uppercase tracking-tighter">
                total tokens
              </dt>
              <dd className="text-[11px] font-mono text-terminal-text">
                {totals.total.toLocaleString()}
              </dd>
            </div>
            <div className="flex flex-col gap-1">
              <dt className="text-[10px] font-mono text-terminal-muted uppercase tracking-tighter">
                input
              </dt>
              <dd className="text-[11px] font-mono text-terminal-text">
                {totals.input.toLocaleString()}
              </dd>
            </div>
            <div className="flex flex-col gap-1">
              <dt className="text-[10px] font-mono text-terminal-muted uppercase tracking-tighter">
                output
              </dt>
              <dd className="text-[11px] font-mono text-terminal-text">
                {totals.output.toLocaleString()}
              </dd>
            </div>
            <div className="flex flex-col gap-1">
              <dt className="text-[10px] font-mono text-terminal-muted uppercase tracking-tighter">
                reasoning
              </dt>
              <dd className="text-[11px] font-mono text-terminal-text">
                {totals.reasoning.toLocaleString()}
              </dd>
            </div>
            <div className="flex flex-col gap-1">
              <dt className="text-[10px] font-mono text-terminal-muted uppercase tracking-tighter">
                cache read
              </dt>
              <dd className="text-[11px] font-mono text-terminal-text">
                {totals.cacheRead.toLocaleString()}
              </dd>
            </div>
            <div className="flex flex-col gap-1">
              <dt className="text-[10px] font-mono text-terminal-muted uppercase tracking-tighter">
                cache write
              </dt>
              <dd className="text-[11px] font-mono text-terminal-text">
                {totals.cacheWrite.toLocaleString()}
              </dd>
            </div>
          </dl>
        </section>

        {/* Section 2: active subagents */}
        <section className="space-y-3">
          <div className="flex items-center justify-between px-3 py-2 border-b border-terminal-border/40 bg-terminal-surface/40">
            <span className="text-[10px] font-mono text-terminal-muted uppercase tracking-wider">
              active subagents
            </span>
            <Badge variant="subagent" size="sm">
              view-only
            </Badge>
          </div>
          <div className="flex flex-col gap-2">
            {subagents.length === 0 ? (
              <div className="px-3 py-3 text-[11px] font-mono text-terminal-muted text-center">
                no subagents
              </div>
            ) : (
              subagents.map((subagent) => (
                <SubagentCard
                  key={subagent.id}
                  session={subagent}
                  selected={subagent.id === selectedSubagentSessionId}
                  activeTool={activeToolBySubagent[subagent.id] ?? null}
                  interrupted={interruptedIds.includes(subagent.id)}
                  onSelect={onSelectSubagent}
                />
              ))
            )}
          </div>
        </section>

        {/* Section 3: connected MCP servers */}
        <section className="space-y-3">
          <div className="flex items-center justify-between px-3 py-2 border-b border-terminal-border/40 bg-terminal-surface/40">
            <span className="text-[10px] font-mono text-terminal-muted uppercase tracking-wider">
              connected mcp servers
            </span>
            <span className="text-[10px] font-mono text-terminal-text">1</span>
          </div>
          <div className="px-3 py-3">
            <div className="flex items-center gap-3">
              <span
                className={cn(
                  "w-2 h-2 rounded-full",
                  connected ? "bg-terminal-accent" : "bg-terminal-muted",
                )}
              />
              <span className="flex-1 text-[11px] font-mono text-terminal-text truncate">
                mahcode-mcp
              </span>
              <Badge variant={connected ? "running" : "idle"} size="sm">
                {connected ? "active" : "inactive"}
              </Badge>
            </div>
          </div>
        </section>
      </div>
    </aside>
  )
}
