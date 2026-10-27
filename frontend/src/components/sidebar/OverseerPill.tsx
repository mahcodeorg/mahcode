// ---------------------------------------------------------------------------
// OverseerPill — clickable top navigation pill showing overseer status.
//
//   Overseer: Idle   → no evaluation underway or recently completed.
//   Overseer: Active → pulse animation while an evaluation is underway or
//                      recently completed.
// Clicking the pill opens the OverseerInspector drawer.
// ---------------------------------------------------------------------------

interface OverseerPillProps {
  active: boolean
  onClick: () => void
}

export function OverseerPill({ active, onClick }: OverseerPillProps): JSX.Element {
  return (
    <button
      type="button"
      onClick={onClick}
      className={`inline-flex items-center gap-1.5 rounded-full border font-mono font-medium uppercase tracking-tighter select-none text-[9px] px-2 py-0.5 transition-colors ${
        active
          ? "animate-pulse border-cyan-400 bg-cyan-400/10 text-cyan-400"
          : "border-terminal-border/60 bg-terminal-surface/40 text-terminal-muted hover:bg-terminal-surface/50"
      }`}
      aria-label={active ? "Overseer: Active" : "Overseer: Idle"}
    >
      {active ? "Overseer: Active" : "Overseer: Idle"}
    </button>
  )
}
