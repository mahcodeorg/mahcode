import { clsx } from 'clsx';
import { CalendarClock, Brain, Settings } from 'lucide-react';
import type { LucideIcon } from 'lucide-react';

export interface LeftNavRailProps {
  automationsActive?: boolean;
  memoriesActive?: boolean;
  settingsActive?: boolean;
  onOpenAutomations: () => void;
  onOpenMemories: () => void;
  onOpenSettings: () => void;
}

interface RailButtonProps {
  icon: LucideIcon;
  label: string;
  active?: boolean;
  onClick: () => void;
}

/** 40px hit target around a 32px surface; the active one also gets an edge bar, so colour is not the only cue. */
function RailButton({ icon: Icon, label, active = false, onClick }: RailButtonProps) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-label={label}
      aria-current={active ? 'page' : undefined}
      className="group relative flex h-10 w-10 shrink-0 items-center justify-center focus-visible:outline-none"
    >
      {active ? (
        <span aria-hidden="true" className="absolute -left-1 top-2.5 h-5 w-[3px] rounded-r-full bg-accent" />
      ) : null}
      <span
        className={clsx(
          'flex h-8 w-8 items-center justify-center rounded-md transition-colors group-focus-visible:ring-2 group-focus-visible:ring-accent motion-reduce:transition-none',
          active ? 'bg-accent/[0.14] text-accent' : 'text-muted group-hover:bg-fg/[0.08] group-hover:text-fg',
        )}
      >
        <Icon size={18} strokeWidth={1.75} aria-hidden="true" />
      </span>
      <span
        role="tooltip"
        aria-hidden="true"
        className="pointer-events-none absolute left-full top-1/2 z-50 ml-2 -translate-y-1/2 whitespace-nowrap rounded-md border border-border bg-panel px-2 py-1 text-xs text-fg opacity-0 shadow-floating transition-opacity group-hover:opacity-100 group-focus-visible:opacity-100 motion-reduce:transition-none"
      >
        {label}
      </span>
    </button>
  );
}

/**
 * Far-left vertical activity rail for the desktop shell: Automations and Memories
 * at the top, Settings at the bottom. The paddings line the first icon up with the
 * sidebar's host row and the Settings divider with the sidebar footer's.
 */
export function LeftNavRail({
  automationsActive = false,
  memoriesActive = false,
  settingsActive = false,
  onOpenAutomations,
  onOpenMemories,
  onOpenSettings,
}: LeftNavRailProps) {
  return (
    <nav
      aria-label="Primary navigation"
      className="relative z-30 flex h-full w-[49px] shrink-0 flex-col items-center border-r border-border bg-shell pt-[7px] select-none"
    >
      <div className="flex flex-col items-center gap-1">
        <RailButton icon={CalendarClock} label="Automations" active={automationsActive} onClick={onOpenAutomations} />
        <RailButton icon={Brain} label="Memories" active={memoriesActive} onClick={onOpenMemories} />
      </div>
      <div className="mt-auto flex h-[41px] w-full shrink-0 items-center justify-center border-t border-border">
        <RailButton icon={Settings} label="Settings" active={settingsActive} onClick={onOpenSettings} />
      </div>
    </nav>
  );
}
