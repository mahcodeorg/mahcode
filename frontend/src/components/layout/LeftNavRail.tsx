import { clsx } from 'clsx';
import { Brain, CalendarClock, Settings } from 'lucide-react';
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

function RailButton({ icon: Icon, label, active = false, onClick }: RailButtonProps) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-label={label}
      title={label}
      aria-current={active ? 'page' : undefined}
      className={clsx(
        'group relative flex h-8 w-8 items-center justify-center rounded-lg transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/60',
        active
          ? 'bg-fg/10 text-fg'
          : 'text-muted hover:bg-fg/[0.07] hover:text-fg',
      )}
    >
      {active ? (
        <span
          aria-hidden="true"
          className="absolute -left-1.5 h-4 w-[2px] rounded-r-full bg-accent"
        />
      ) : null}
      <Icon size={17} strokeWidth={active ? 2 : 1.75} aria-hidden="true" />
    </button>
  );
}

/**
 * Compact far-left vertical icon rail for the desktop shell.
 * Hosts primary utility panels (Automations, Memories) at the top and Settings at the bottom.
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
      className="flex h-full w-11 shrink-0 flex-col items-center border-r border-border bg-shell py-2 select-none"
    >
      <div className="flex flex-col items-center gap-1.5">
        <RailButton
          icon={CalendarClock}
          label="Automations"
          active={automationsActive}
          onClick={onOpenAutomations}
        />
        <RailButton
          icon={Brain}
          label="Memories"
          active={memoriesActive}
          onClick={onOpenMemories}
        />
      </div>

      <div className="mt-auto flex flex-col items-center gap-1.5">
        <RailButton
          icon={Settings}
          label="Settings"
          active={settingsActive}
          onClick={onOpenSettings}
        />
      </div>
    </nav>
  );
}
