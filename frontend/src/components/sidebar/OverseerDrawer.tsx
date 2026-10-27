// ---------------------------------------------------------------------------
// OverseerDrawer — slide-out, view-only inspector for overseer evaluation runs.
//
// The drawer displays overseer run history (recipe, trigger, action taken,
// duration) plus collapsible per-run details: messages digested, Chain-of-
// Thought trace, and tool calls executed. It contains no input controls:
// direct user input belongs strictly to the parent session.
// ---------------------------------------------------------------------------

import { useCallback, useEffect, useMemo, useState } from "react"
import { ChevronDown, ChevronUp, X } from "lucide-react"
import { cn } from "@/components/ui"
import { Badge } from "@/components/ui/Badge"
import { ThinkingAccordion } from "@/components/chat/ThinkingAccordion"
import { ToolCard } from "@/components/chat/ToolCard"
import type { BadgeProps } from "@/components/ui"
import type { OverseerRunRecord } from "@/types"

// ---------------------------------------------------------------------------
// Styling helpers
// ---------------------------------------------------------------------------

const RECIPE_COLORS: Record<string, string> = {
  "watcher.md": "border-cyan-400/30 bg-cyan-400/10 text-cyan-400",
  "onstop.md": "border-amber-500/30 bg-amber-500/10 text-amber-400",
  "compact.md": "border-green-400/30 bg-green-400/10 text-green-400",
}

function recipeClasses(recipe: string): string {
  return RECIPE_COLORS[recipe] ?? "border-terminal-border/60 bg-terminal-surface/40 text-terminal-muted"
}

function actionVariant(action: string): BadgeProps["variant"] {
  const lower = action.toLowerCase()
  if (lower.includes("none") || lower.includes("on track")) {
    return "idle"
  }
  if (lower.includes("send_message") || lower.includes("poke")) {
    return "overseer"
  }
  if (lower.includes("interrupt")) {
    return "interrupted"
  }
  if (lower.includes("compact")) {
    return "completed"
  }
  return "idle"
}

function formatTimestamp(iso: string): string {
  return new Date(iso).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })
}

// ---------------------------------------------------------------------------
// OverseerDrawer
// ---------------------------------------------------------------------------

interface OverseerDrawerProps {
  open: boolean
  onClose: () => void
  /** Overseer run history, newest first. */
  runs: OverseerRunRecord[]
  /** Run id to highlight with an amber border (set from [Inspect Run]). */
  highlightedRunId: string | null
}

export function OverseerDrawer({
  open,
  onClose,
  runs,
  highlightedRunId,
}: OverseerDrawerProps): JSX.Element {
  const [filterRecipe, setFilterRecipe] = useState<string>("all")
  const [expandedRunId, setExpandedRunId] = useState<string | null>(null)

  const recipes = useMemo(
    () => ["all", ...Array.from(new Set(runs.map((run) => run.recipe)))],
    [runs],
  )

  const filteredRuns = useMemo(
    () =>
      filterRecipe === "all"
        ? runs
        : runs.filter((run) => run.recipe === filterRecipe),
    [runs, filterRecipe],
  )

  const toggleRun = useCallback((runId: string): void => {
    setExpandedRunId((prev) => (prev === runId ? null : runId))
  }, [])

  const handleKeyDown = useCallback(
    (event: KeyboardEvent): void => {
      if (event.key === "Escape") {
        onClose()
      }
    },
    [onClose],
  )

  useEffect(() => {
    window.addEventListener("keydown", handleKeyDown)
    return () => {
      window.removeEventListener("keydown", handleKeyDown)
    }
  }, [handleKeyDown])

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
        aria-label="Overseer inspection"
        aria-hidden={!open}
      >
        <div className="flex shrink-0 items-center justify-between border-b border-terminal-border px-4 py-3 bg-terminal-bg/40">
          <div className="flex flex-col gap-0.5">
            <span className="font-mono font-semibold text-terminal-text truncate">
              Overseer Inspection
            </span>
            <span className="text-[10px] font-mono text-terminal-muted">
              evaluation run history
            </span>
          </div>
          <div className="flex items-center gap-2 flex-shrink-0">
            {recipes.map((recipe) => (
              <button
                key={recipe}
                type="button"
                onClick={(): void => setFilterRecipe(recipe)}
                className={cn(
                  "flex items-center rounded-full border font-mono font-medium uppercase tracking-tighter text-[9px] px-2 py-0.5 transition-colors",
                  recipe === filterRecipe
                    ? "bg-terminal-accent text-terminal-accent-fg border-transparent"
                    : recipeClasses(recipe),
                )}
              >
                {recipe === "all" ? "all recipes" : recipe}
              </button>
            ))}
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

        <div className="flex-1 min-w-0 overflow-y-auto scrollbar-thin p-4 space-y-3">
          {filteredRuns.length === 0 ? (
            <div className="text-[11px] font-mono text-terminal-muted text-center py-12">
              {runs.length === 0
                ? "no overseer runs recorded yet"
                : "no runs match this filter"}
            </div>
          ) : (
            <>
              {filteredRuns.map((run) => {
                const isHighlighted = run.id === highlightedRunId
                const isExpanded = expandedRunId === run.id
                return (
                  <section
                    key={run.id}
                    className={cn(
                      "flex flex-col overflow-hidden border rounded-lg transition-colors duration-200",
                      isHighlighted
                        ? "border-amber-500 bg-amber-500/5"
                        : "border-terminal-border/30 bg-terminal-bg/20",
                    )}
                  >
                    <div className="flex items-center justify-between gap-2 px-3 py-2 border-b border-terminal-border/40 bg-terminal-surface/40">
                      <div className="flex items-center gap-2">
                        <Badge variant="overseer" size="sm">
                          {run.recipe}
                        </Badge>
                        <span
                          className="flex items-center gap-1 rounded-full border border-terminal-border/40 bg-terminal-bg px-2 py-0.5 text-[9px] font-mono text-terminal-muted"
                          title={run.trigger}
                        >
                          {run.trigger}
                        </span>
                      </div>
                      <div className="flex items-center gap-1.5 text-[10px] font-mono text-terminal-muted">
                        <span>{run.duration_ms}ms</span>
                        <span className="text-terminal-accent">·</span>
                        <span title={run.created_at}>
                          {formatTimestamp(run.created_at)}
                        </span>
                      </div>
                    </div>

                    <div className="px-3 py-2">
                      <Badge
                        variant={actionVariant(run.action_taken)}
                        size="sm"
                      >
                        {run.action_taken}
                      </Badge>
                      <span className="ml-2 text-[10px] font-mono text-terminal-muted">
                        {run.messages_digested} messages digested
                      </span>
                    </div>

                    <button
                      type="button"
                      onClick={(): void => toggleRun(run.id)}
                      className="flex w-full cursor-pointer items-center justify-between gap-2 px-3 py-2 text-left select-none"
                      aria-expanded={isExpanded}
                      aria-label={isExpanded ? "Collapse run details" : "Expand run details"}
                    >
                      <span className="text-[10px] font-mono text-terminal-text">
                        details
                      </span>
                      {isExpanded ? (
                        <ChevronUp size={14} className="text-terminal-muted" />
                      ) : (
                        <ChevronDown size={14} className="text-terminal-muted" />
                      )}
                    </button>

                    {isExpanded && (
                      <div className="border-t border-terminal-border/40 bg-terminal-surface/30">
                        {run.thinking !== null && run.thinking.length > 0 && (
                          <section className="px-3 py-3">
                            <span className="text-[10px] font-mono text-terminal-muted uppercase tracking-wider block mb-2">
                              thinking trace
                            </span>
                            <ThinkingAccordion
                              thinking={run.thinking}
                              streaming={false}
                              elapsedMs={run.duration_ms}
                              tokenCount={null}
                            />
                          </section>
                        )}
                        {run.tool_calls.length > 0 && (
                          <section className="px-3 py-3 border-t border-terminal-border/40">
                            <span className="text-[10px] font-mono text-terminal-muted uppercase tracking-wider block mb-2">
                              tool calls executed
                            </span>
                            <div className="flex flex-col gap-2">
                              {run.tool_calls.map((call) => (
                                <ToolCard
                                  key={call.id}
                                  call={call}
                                  result={null}
                                  status="completed"
                                  durationMs={null}
                                />
                              ))}
                            </div>
                          </section>
                        )}
                        {run.thinking === null && run.tool_calls.length === 0 && (
                          <div className="px-3 py-3 text-[11px] font-mono text-terminal-muted text-center">
                            no additional details recorded
                          </div>
                        )}
                      </div>
                    )}
                  </section>
                )
              })}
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
