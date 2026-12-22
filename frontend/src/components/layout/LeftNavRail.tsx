import { clsx } from 'clsx';
import { Brain, CalendarClock, Check, Plus, QrCode, Server, Settings, Settings2 } from 'lucide-react';
import type { LucideIcon } from 'lucide-react';
import { useRef, useState } from 'react';
import { Menu, MenuItem, MenuLabel, MenuSeparator } from '../ui/Menu';
import { ConnectionKindBadge, StatusDot } from './sidebar/ServerTabs';
import { shortcutLabel, type ServerTab } from './sidebar/serverTabModel';

export interface LeftNavRailConnections {
  tabs: ServerTab[];
  mac: boolean;
  onSelect: (id: string) => void;
  onAddServer: () => void;
  onPair: () => void;
  onManage: () => void;
}

export interface LeftNavRailProps {
  connections?: LeftNavRailConnections;
  automationsActive?: boolean;
  memoriesActive?: boolean;
  settingsActive?: boolean;
  onOpenAutomations: () => void;
  onOpenMemories: () => void;
  onOpenSettings: () => void;
}

interface RailAccent {
  bar: string;
  dot: string;
  tileIdle: string;
  tileActive: string;
  labelIdle: string;
  labelActive: string;
  tooltipBadge: string;
}

const RAIL_ACCENTS = {
  connections: {
    bar: 'bg-emerald-500',
    dot: 'bg-emerald-500',
    tileIdle:
      'bg-emerald-500/[0.12] text-emerald-600 ring-1 ring-inset ring-emerald-500/15 group-hover:bg-emerald-500/20 group-hover:ring-emerald-500/35 dark:text-emerald-400',
    tileActive:
      'bg-emerald-500/20 text-emerald-700 shadow-sm ring-1 ring-inset ring-emerald-500/40 dark:text-emerald-300',
    labelIdle: 'text-muted group-hover:text-emerald-700 dark:group-hover:text-emerald-300',
    labelActive: 'text-emerald-700 dark:text-emerald-300',
    tooltipBadge: 'bg-emerald-500/15 text-emerald-600 dark:text-emerald-400',
  },
  automations: {
    bar: 'bg-sky-500',
    dot: 'bg-sky-500',
    tileIdle:
      'bg-sky-500/[0.12] text-sky-600 ring-1 ring-inset ring-sky-500/15 group-hover:bg-sky-500/20 group-hover:ring-sky-500/35 dark:text-sky-400',
    tileActive:
      'bg-sky-500/20 text-sky-700 shadow-sm ring-1 ring-inset ring-sky-500/40 dark:text-sky-300',
    labelIdle: 'text-muted group-hover:text-sky-700 dark:group-hover:text-sky-300',
    labelActive: 'text-sky-700 dark:text-sky-300',
    tooltipBadge: 'bg-sky-500/15 text-sky-600 dark:text-sky-400',
  },
  memories: {
    bar: 'bg-violet-500',
    dot: 'bg-violet-500',
    tileIdle:
      'bg-violet-500/[0.12] text-violet-600 ring-1 ring-inset ring-violet-500/15 group-hover:bg-violet-500/20 group-hover:ring-violet-500/35 dark:text-violet-400',
    tileActive:
      'bg-violet-500/20 text-violet-700 shadow-sm ring-1 ring-inset ring-violet-500/40 dark:text-violet-300',
    labelIdle: 'text-muted group-hover:text-violet-700 dark:group-hover:text-violet-300',
    labelActive: 'text-violet-700 dark:text-violet-300',
    tooltipBadge: 'bg-violet-500/15 text-violet-600 dark:text-violet-400',
  },
  settings: {
    bar: 'bg-amber-500',
    dot: 'bg-amber-500',
    tileIdle:
      'bg-amber-500/[0.12] text-amber-600 ring-1 ring-inset ring-amber-500/15 group-hover:bg-amber-500/20 group-hover:ring-amber-500/35 dark:text-amber-400',
    tileActive:
      'bg-amber-500/20 text-amber-700 shadow-sm ring-1 ring-inset ring-amber-500/40 dark:text-amber-300',
    labelIdle: 'text-muted group-hover:text-amber-700 dark:group-hover:text-amber-300',
    labelActive: 'text-amber-700 dark:text-amber-300',
    tooltipBadge: 'bg-amber-500/15 text-amber-600 dark:text-amber-400',
  },
} satisfies Record<string, RailAccent>;

interface RailButtonProps {
  icon: LucideIcon;
  label: string;
  shortLabel: string;
  description: string;
  accent: RailAccent;
  active?: boolean;
  onClick: () => void;
}

function RailButton({
  icon: Icon,
  label,
  shortLabel,
  description,
  accent,
  active = false,
  onClick,
}: RailButtonProps) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-label={label}
      aria-current={active ? 'page' : undefined}
      className="group relative flex w-full flex-col items-center gap-1 py-1 focus-visible:outline-none"
    >
      {active ? (
        <span
          aria-hidden="true"
          className={clsx(
            'absolute left-0 top-3 h-6 w-[3px] rounded-r-full',
            accent.bar,
          )}
        />
      ) : null}

      <span
        className={clsx(
          'flex h-10 w-10 items-center justify-center rounded-xl transition-all duration-150 group-hover:scale-[1.05] group-active:scale-[0.98] group-focus-visible:ring-2 group-focus-visible:ring-accent/70 group-focus-visible:ring-offset-1 group-focus-visible:ring-offset-shell motion-reduce:transform-none motion-reduce:transition-none',
          active ? accent.tileActive : accent.tileIdle,
        )}
      >
        <Icon size={19} strokeWidth={active ? 2.15 : 1.85} aria-hidden="true" />
      </span>

      <span
        aria-hidden="true"
        className={clsx(
          'text-[10px] font-medium leading-tight tracking-tight transition-colors duration-150 motion-reduce:transition-none',
          active ? accent.labelActive : accent.labelIdle,
        )}
      >
        {shortLabel}
      </span>

      {/* Instant hover/focus card (avoids native title delay) */}
      <span
        role="tooltip"
        aria-hidden="true"
        className="pointer-events-none absolute left-full top-1/2 z-50 ml-2.5 flex -translate-x-1 -translate-y-1/2 items-center gap-2.5 whitespace-nowrap rounded-lg border border-border bg-panel px-2.5 py-1.5 opacity-0 shadow-floating transition-all duration-150 group-hover:translate-x-0 group-hover:opacity-100 group-focus-visible:translate-x-0 group-focus-visible:opacity-100 motion-reduce:transform-none motion-reduce:transition-none"
      >
        <span
          className={clsx(
            'flex h-7 w-7 shrink-0 items-center justify-center rounded-md',
            accent.tooltipBadge,
          )}
        >
          <Icon size={14} strokeWidth={2} aria-hidden="true" />
        </span>
        <span className="flex flex-col text-left">
          <span className="flex items-center gap-1.5 text-xs font-semibold leading-tight text-fg">
            <span className={clsx('h-1.5 w-1.5 rounded-full', accent.dot)} />
            {label}
          </span>
          <span className="text-[11px] leading-tight text-muted">
            {description}
          </span>
        </span>
      </span>
    </button>
  );
}

function ConnectionsRailButton({
  connections,
}: {
  connections: LeftNavRailConnections;
}) {
  const { tabs, mac, onSelect, onAddServer, onPair, onManage } = connections;
  const anchorRef = useRef<HTMLButtonElement>(null);
  const [menuOpen, setMenuOpen] = useState(false);
  const activeTab = tabs.find((t) => t.active) ?? tabs[0];
  const activeName = activeTab?.name || 'Hosts';
  const status = activeTab?.status ?? 'idle';
  const accent = RAIL_ACCENTS.connections;

  const pick = (run: () => void) => () => {
    setMenuOpen(false);
    run();
  };

  return (
    <>
      <button
        ref={anchorRef}
        type="button"
        onClick={() => setMenuOpen((open) => !open)}
        aria-label={activeTab ? `Connections · ${activeTab.name}` : 'Connections'}
        aria-haspopup="menu"
        aria-expanded={menuOpen}
        className="group relative flex w-full flex-col items-center gap-1 py-1 focus-visible:outline-none"
      >
        <span
          className={clsx(
            'relative flex h-10 w-10 items-center justify-center rounded-xl transition-all duration-150 group-hover:scale-[1.05] group-active:scale-[0.98] group-focus-visible:ring-2 group-focus-visible:ring-accent/70 group-focus-visible:ring-offset-1 group-focus-visible:ring-offset-shell motion-reduce:transform-none motion-reduce:transition-none',
            menuOpen ? accent.tileActive : accent.tileIdle,
          )}
        >
          <Server size={19} strokeWidth={menuOpen ? 2.15 : 1.85} aria-hidden="true" />
          <StatusDot
            status={status}
            className="absolute -right-0.5 -top-0.5 h-2.5 w-2.5 ring-2 ring-shell"
          />
        </span>

        <span
          aria-hidden="true"
          className={clsx(
            'max-w-[56px] truncate text-[10px] font-medium leading-tight tracking-tight transition-colors duration-150 motion-reduce:transition-none',
            menuOpen ? accent.labelActive : accent.labelIdle,
          )}
        >
          {activeName}
        </span>

        {!menuOpen ? (
          <span
            role="tooltip"
            aria-hidden="true"
            className="pointer-events-none absolute left-full top-1/2 z-50 ml-2.5 flex -translate-x-1 -translate-y-1/2 items-center gap-2.5 whitespace-nowrap rounded-lg border border-border bg-panel px-2.5 py-1.5 opacity-0 shadow-floating transition-all duration-150 group-hover:translate-x-0 group-hover:opacity-100 group-focus-visible:translate-x-0 group-focus-visible:opacity-100 motion-reduce:transform-none motion-reduce:transition-none"
          >
            <span
              className={clsx(
                'flex h-7 w-7 shrink-0 items-center justify-center rounded-md',
                accent.tooltipBadge,
              )}
            >
              <Server size={14} strokeWidth={2} aria-hidden="true" />
            </span>
            <span className="flex flex-col text-left">
              <span className="flex items-center gap-1.5 text-xs font-semibold leading-tight text-fg">
                <StatusDot status={status} />
                {activeTab ? activeTab.name : 'Connections'}
                {activeTab ? <ConnectionKindBadge relay={activeTab.relay} /> : null}
              </span>
              <span className="text-[11px] leading-tight text-muted">
                {tabs.length > 1
                  ? `Switch or manage connections · ${tabs.length} servers`
                  : 'Switch or manage connections'}
              </span>
            </span>
          </span>
        ) : null}
      </button>

      {menuOpen && (
        <Menu
          anchorRef={anchorRef}
          onClose={() => setMenuOpen(false)}
          label="Servers"
          width={264}
          align="start"
        >
          <MenuLabel>Servers</MenuLabel>
          {tabs.map((tab) => (
            <MenuItem
              key={tab.id}
              icon={<StatusDot status={tab.status} />}
              onSelect={pick(() => !tab.active && onSelect(tab.id))}
            >
              <span className="flex min-w-0 flex-1 items-center gap-2">
                <span className={clsx('min-w-0 flex-1 truncate', tab.active && 'font-medium')}>
                  {tab.name}
                </span>
                <ConnectionKindBadge relay={tab.relay} />
                <span className="flex shrink-0 items-center gap-1.5 text-xs text-faint">
                  {tab.shortcut && shortcutLabel(tab.shortcut, mac)}
                  {tab.active && <Check className="h-3.5 w-3.5 text-muted" aria-label="current" />}
                </span>
              </span>
            </MenuItem>
          ))}
          <MenuSeparator />
          <MenuItem icon={<Plus className="h-4 w-4" />} onSelect={pick(onAddServer)}>
            Add server…
          </MenuItem>
          <MenuItem icon={<QrCode className="h-4 w-4" />} onSelect={pick(onPair)}>
            Pair via relay…
          </MenuItem>
          <MenuItem icon={<Settings2 className="h-4 w-4" />} onSelect={pick(onManage)}>
            Manage servers…
          </MenuItem>
        </Menu>
      )}
    </>
  );
}

/**
 * Far-left vertical activity rail for the desktop shell.
 * Hosts Connections, primary utility panels (Automations, Memories) at the top and Settings at the bottom.
 */
export function LeftNavRail({
  connections,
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
      className="relative z-30 flex h-full w-16 shrink-0 flex-col items-center border-r border-border/80 bg-shell py-2.5 select-none"
    >
      <div className="flex w-full flex-col items-center gap-2">
        {connections ? (
          <>
            <ConnectionsRailButton connections={connections} />
            <div role="separator" aria-orientation="horizontal" className="my-0.5 h-px w-8 bg-border/60" />
          </>
        ) : null}
        <RailButton
          icon={CalendarClock}
          label="Automations"
          shortLabel="Auto"
          description="Scheduled tasks & reminders"
          accent={RAIL_ACCENTS.automations}
          active={automationsActive}
          onClick={onOpenAutomations}
        />
        <RailButton
          icon={Brain}
          label="Memories"
          shortLabel="Memory"
          description="Long-term notes & context"
          accent={RAIL_ACCENTS.memories}
          active={memoriesActive}
          onClick={onOpenMemories}
        />
      </div>

      <div className="mt-auto flex w-full flex-col items-center gap-2">
        <RailButton
          icon={Settings}
          label="Settings"
          shortLabel="Settings"
          description="Providers, theme & daemon"
          accent={RAIL_ACCENTS.settings}
          active={settingsActive}
          onClick={onOpenSettings}
        />
      </div>
    </nav>
  );
}
