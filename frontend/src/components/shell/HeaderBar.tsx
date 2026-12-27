import { PanelLeft, PanelRight, Search } from 'lucide-react';
import { paletteKeys } from '../../lib/keyNames';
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
  /** Pinned-session chip strip (desktop). */
  pinned?: ReactNode;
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
  pinned,
}: HeaderBarProps) {
  return (
    <header className="flex h-10 shrink-0 items-center gap-2 border-b border-border bg-shell px-2.5">
      {onToggleSidebar ? (
        <button
          type="button"
          aria-label={sidebarOpen ? 'Hide sidebar' : 'Show sidebar'}
          aria-pressed={sidebarOpen}
          onClick={onToggleSidebar}
          className="inline-flex h-7 w-7 items-center justify-center rounded-md text-muted transition-colors hover:text-fg hover:bg-fg/10"
        >
          <PanelLeft size={15} />
        </button>
      ) : null}

      <div className="flex min-w-0 flex-1 items-baseline gap-2">
        {title ? (
          <h1 className="truncate text-[13px] font-medium text-fg">
            {title}
          </h1>
        ) : null}
        {subtitle ? (
          <span className="truncate font-mono text-[11px] text-muted">
            {subtitle}
          </span>
        ) : null}
      </div>

      {pinned}

      {onOpenPalette ? (
        <button
          type="button"
          onClick={onOpenPalette}
          aria-label="Open command palette"
          className="hidden h-7 items-center gap-1.5 rounded-md border border-input-border bg-surface px-2 text-2xs text-muted transition-colors hover:text-fg sm:inline-flex"
        >
          <Search size={12} />
          <span>Search</span>
          <kbd className="rounded bg-raised px-1 font-mono text-[10px]">{paletteKeys()}</kbd>
        </button>
      ) : null}

      {actions}

      {onToggleRightPanel ? (
        <button
          type="button"
          aria-label={rightPanelOpen ? 'Hide review panel' : 'Show review panel'}
          aria-pressed={rightPanelOpen}
          onClick={onToggleRightPanel}
          className="inline-flex h-7 w-7 items-center justify-center rounded-md text-muted transition-colors hover:text-fg hover:bg-fg/10"
        >
          <PanelRight size={15} />
        </button>
      ) : null}
    </header>
  );
}
