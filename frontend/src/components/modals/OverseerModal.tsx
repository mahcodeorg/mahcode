// ---------------------------------------------------------------------------
// OverseerModal — centered configuration modal for the supervising overseer.
//
// - Master toggle: `Enable Overseer` (disabled by default).
// - Checkbox list of recipes with status indicators.
// - Auto-scaffolding notes.
// ---------------------------------------------------------------------------


import { AlertTriangle, ShieldAlert } from "lucide-react"
import { Button } from "@/components/ui/Button"
import { Badge } from "@/components/ui/Badge"
import { Modal } from "@/components/ui/Modal"
import { cn } from "@/components/ui"

interface OverseerRecipe {
  id: string
  name: string
  description: string
  enabled: boolean
}

interface OverseerModalProps {
  open: boolean
  onClose: () => void
  enabled: boolean
  onToggleMaster: (enabled: boolean) => void
  recipes: OverseerRecipe[]
  onToggleRecipe: (recipeId: string, enabled: boolean) => void
}

export function OverseerModal({
  open,
  onClose,
  enabled,
  onToggleMaster,
  recipes,
  onToggleRecipe,
}: OverseerModalProps): JSX.Element | null {
  if (!open) {
    return null
  }

  return (
    <Modal open={open} onClose={onClose}>
      <div className="flex flex-col gap-4">
        <div className="flex items-center justify-between border-b border-terminal-border px-4 py-3">
          <span className="font-mono font-semibold text-terminal-text">
            overseer
          </span>
          <button
            type="button"
            onClick={onClose}
            className="-mx-1.5 -my-1.5 p-1.5 text-terminal-muted hover:text-terminal-text"
            aria-label="Close dialog"
          >
            <AlertTriangle size={14} strokeWidth={2} />
          </button>
        </div>

        {/* Master toggle — disabled by default. */}
        <div className="px-4">
          <button
            type="button"
            role="switch"
            aria-checked={enabled}
            onClick={() => onToggleMaster(!enabled)}
            className={cn(
              "flex w-full items-center gap-3 rounded border px-3 py-2 text-left transition-colors",
              enabled
                ? "border-terminal-accent/40 bg-terminal-accent/5 text-terminal-accent"
                : "border-terminal-border hover:bg-terminal-surface/40",
            )}
          >
            <ShieldAlert
              size={16}
              className={cn("shrink-0", enabled ? "text-terminal-accent" : "text-terminal-muted")}
            />
            <div className="flex flex-col gap-0.5">
              <span className="font-mono text-sm text-terminal-text">
                Enable Overseer
              </span>
              <span className="text-[10px] font-mono text-terminal-muted">
                {enabled ? "active" : "disabled by default"}
              </span>
            </div>
          </button>
        </div>

        {/* Recipes. */}
        <div className="px-4 space-y-2">
          <span className="block px-3 py-1 text-[9px] font-mono text-terminal-muted uppercase tracking-wider">
            recipes
          </span>
          {recipes.length === 0 ? (
            <p className="px-3 py-2 text-[11px] font-mono text-terminal-muted text-center">
              no recipes configured
            </p>
          ) : (
            recipes.map((recipe) => {
              const active = recipe.enabled
              return (
                <button
                  key={recipe.id}
                  type="button"
                  role="checkbox"
                  aria-checked={active}
                  onClick={() => onToggleRecipe(recipe.id, !active)}
                  className={cn(
                    "flex w-full items-center gap-3 rounded border px-3 py-2 text-left transition-colors",
                    active
                      ? "border-terminal-accent/40 bg-terminal-accent/5 text-terminal-accent"
                      : "border-transparent hover:bg-terminal-surface/40",
                  )}
                >
                  <span className="shrink-0 w-4 h-4 rounded border flex items-center justify-center text-[10px]">
                    {active ? (
                      <span className="text-terminal-accent">✔</span>
                    ) : (
                      <span className="text-transparent" />
                    )}
                  </span>
                  <div className="flex flex-col gap-0.5">
                    <span className="font-mono text-sm text-terminal-text">
                      {recipe.name}
                    </span>
                    <span className="text-[10px] font-mono text-terminal-muted">
                      {recipe.description}
                    </span>
                  </div>
                  <Badge
                    variant={active ? "running" : "idle"}
                    size="sm"
                  >
                    {active ? "armed" : "disarmed"}
                  </Badge>
                </button>
              )
            })
          )}
        </div>

        {/* Auto-scaffolding notes. */}
        <div className="px-4 border border-terminal-border/40 rounded-lg bg-terminal-surface/20">
          <div className="flex items-start gap-2 px-3 py-2">
            <AlertTriangle size={14} className="shrink-0 text-terminal-muted mt-0.5" />
            <div className="flex flex-col gap-1">
              <span className="font-mono text-[10px] font-semibold text-terminal-text">
                auto-scaffolding notes
              </span>
              <p className="text-[10px] font-mono text-terminal-muted leading-relaxed">
                recipes scaffold into <span className="font-mono text-terminal-text">.mahcode/overseer/</span>
                on first enable.
              </p>
              <p className="text-[10px] font-mono text-terminal-muted leading-relaxed">
                the watcher evaluates the active turn every {"30 messages"} / {"30m drift guard"};{" "}
                onstop handles stall recovery and post-compaction pokes.
              </p>
            </div>
          </div>
        </div>

        <div className="border-t border-terminal-border px-4 py-3 flex items-center justify-between text-[10px] font-mono text-terminal-muted">
          <span>esc to close</span>
          <Button variant="primary" size="sm" onClick={onClose}>
            apply
          </Button>
        </div>
      </div>
    </Modal>
  )
}
