import { clsx } from 'clsx';
import { Brain, CalendarClock, FolderPlus, ListFilter, RefreshCw, Settings } from 'lucide-react';
import { useState } from 'react';
import type { SidebarPrefs } from '../../api/uiState';
import { SidebarOptionsMenu } from '../sidebar/SidebarOptionsMenu';

const BTN =
  'inline-flex h-7 items-center gap-1.5 rounded-md px-2 text-[12px] text-muted transition-colors hover:text-fg hover:bg-fg/10';

export interface SidebarFooterProps {
  prefs: SidebarPrefs;
  error: string | null;
  automationsActive?: boolean;
  memoriesActive?: boolean;
  onChangePrefs: (patch: Partial<SidebarPrefs>) => void;
  onRefresh: () => void;
  /** Shown on narrow/mobile viewports; on desktop these live in the left icon rail. */
  onAutomations?: () => void;
  onMemories?: () => void;
  onAddProject: () => void;
  onOpenSettings?: () => void;
}

/** Sidebar footer: tree actions (add project, options) plus mobile utility links when the left rail is hidden. */
export function SidebarFooter(p: SidebarFooterProps) {
  const [optionsOpen, setOptionsOpen] = useState(false);
  return (
    <div className="relative shrink-0 border-t border-border px-2 py-1.5">
      {p.error ? (
        <button
          type="button"
          onClick={p.onRefresh}
          className="mb-1 flex w-full items-center gap-1.5 rounded-md bg-danger/10 px-2 py-1 text-left text-[11px] text-danger"
        >
          <RefreshCw size={11} className="shrink-0" />
          <span className="min-w-0 truncate">{p.error} — retry</span>
        </button>
      ) : null}
      <div className="flex items-center gap-0.5">
        {p.onAutomations ? (
          <button
            type="button"
            onClick={p.onAutomations}
            aria-label="Automations"
            title="Automations"
            aria-current={p.automationsActive ? 'page' : undefined}
            className={clsx(BTN, p.automationsActive && 'bg-fg/10 text-fg')}
          >
            <CalendarClock size={13} />
            <span className={p.onMemories ? 'sr-only sm:not-sr-only' : undefined}>Automations</span>
          </button>
        ) : null}
        {p.onMemories ? (
          <button
            type="button"
            onClick={p.onMemories}
            aria-label="Memories"
            title="Memories"
            aria-current={p.memoriesActive ? 'page' : undefined}
            className={clsx(BTN, p.memoriesActive && 'bg-fg/10 text-fg')}
          >
            <Brain size={13} />
            <span className="sr-only sm:not-sr-only">Memories</span>
          </button>
        ) : null}
        <div className="flex-1" />
        <button type="button" onClick={p.onAddProject} aria-label="Add project" title="Add project" className={BTN}>
          <FolderPlus size={13} />
        </button>
        <button type="button" onClick={() => setOptionsOpen((o) => !o)} aria-label="Sidebar options" title="Sidebar options" aria-expanded={optionsOpen} className={BTN}>
          <ListFilter size={13} />
        </button>
        {p.onOpenSettings ? (
          <button type="button" onClick={p.onOpenSettings} aria-label="Settings" title="Settings" className={BTN}>
            <Settings size={13} />
          </button>
        ) : null}
      </div>
      {optionsOpen ? (
        <>
          <button type="button" aria-label="Close options" tabIndex={-1} className="fixed inset-0 z-40 cursor-default" onClick={() => setOptionsOpen(false)} />
          <div className="absolute bottom-full left-2 z-50 mb-1">
            <SidebarOptionsMenu open prefs={p.prefs} onChange={p.onChangePrefs} onClose={() => setOptionsOpen(false)} />
          </div>
        </>
      ) : null}
    </div>
  );
}
