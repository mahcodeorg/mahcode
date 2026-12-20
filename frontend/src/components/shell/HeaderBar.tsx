import { PanelLeft, PanelRight, Search } from 'lucide-react';
import type { ReactNode } from 'react';

export interface HeaderBarProps {
  title?: string;
  subtitle?: string;
  sidebarOpen?: boolean;
  rightPanelOpen?: boolean;
  onToggleSidebar?: () => void;
  onToggleRightPanel?: () => void;
  onOpenPalette?: () => void;
  actions?: ReactNode;
}

/** Compact top header bar for the workspace shell (§5.1). */
export function HeaderBar({
  title,
  subtitle,
  sidebarOpen = true,
  rightPanelOpen = false,
  onToggleSidebar,
  onToggleRightPanel,
  onOpenPalette,
  actions,
}: HeaderBarProps) {
  return (
    <header className="flex h-10 shrink-0 items-center gap-2 border-b border-neutral-200 bg-neutral-100/90 px-2.5 dark:border-white/[0.07] dark:bg-[#2a2a2a]">
      {onToggleSidebar ? (
        <button
          type="button"
          aria-label={sidebarOpen ? 'Hide sidebar' : 'Show sidebar'}
          aria-pressed={sidebarOpen}
          onClick={onToggleSidebar}
          className="inline-flex h-7 w-7 items-center justify-center rounded-md text-neutral-600 transition-colors hover:bg-neutral-200/80 hover:text-neutral-900 dark:text-neutral-400 dark:hover:bg-white/10 dark:hover:text-neutral-100"
        >
          <PanelLeft size={15} />
        </button>
      ) : null}

      <div className="flex min-w-0 flex-1 items-baseline gap-2">
        {title ? (
          <h1 className="truncate text-[13px] font-medium text-neutral-900 dark:text-neutral-100">
            {title}
          </h1>
        ) : null}
        {subtitle ? (
          <span className="truncate font-mono text-[11px] text-neutral-500 dark:text-neutral-400">
            {subtitle}
          </span>
        ) : null}
      </div>

      {onOpenPalette ? (
        <button
          type="button"
          onClick={onOpenPalette}
          aria-label="Open command palette"
          className="hidden h-7 items-center gap-1.5 rounded-md border border-neutral-200 bg-white px-2 text-[11px] text-neutral-500 transition-colors hover:text-neutral-900 sm:inline-flex dark:border-white/10 dark:bg-[#262626] dark:text-neutral-400 dark:hover:text-neutral-100"
        >
          <Search size={12} />
          <span>Search</span>
          <kbd className="rounded bg-neutral-100 px-1 font-mono text-[10px] dark:bg-white/10">⌘K</kbd>
        </button>
      ) : null}

      {actions}

      {onToggleRightPanel ? (
        <button
          type="button"
          aria-label={rightPanelOpen ? 'Hide review panel' : 'Show review panel'}
          aria-pressed={rightPanelOpen}
          onClick={onToggleRightPanel}
          className="inline-flex h-7 w-7 items-center justify-center rounded-md text-neutral-600 transition-colors hover:bg-neutral-200/80 hover:text-neutral-900 dark:text-neutral-400 dark:hover:bg-white/10 dark:hover:text-neutral-100"
        >
          <PanelRight size={15} />
        </button>
      ) : null}
    </header>
  );
}
