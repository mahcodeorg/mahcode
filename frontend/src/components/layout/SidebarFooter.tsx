import { clsx } from 'clsx';
import { FolderPlus, ListFilter, RefreshCw, Settings, Timer } from 'lucide-react';
import { useState } from 'react';
import type { SidebarPrefs } from '../../api/uiState';
import { SidebarOptionsMenu } from '../sidebar/SidebarOptionsMenu';

const BTN =
  'inline-flex h-7 items-center gap-1.5 rounded-md px-2 text-[12px] text-neutral-600 transition-colors hover:bg-neutral-200/70 hover:text-neutral-900 dark:text-neutral-400 dark:hover:bg-white/10 dark:hover:text-neutral-100';

export interface SidebarFooterProps {
  prefs: SidebarPrefs;
  error: string | null;
  automationsActive: boolean;
  onChangePrefs: (patch: Partial<SidebarPrefs>) => void;
  onRefresh: () => void;
  onAutomations: () => void;
  onAddProject: () => void;
  onOpenSettings: () => void;
}

/** Sidebar footer: entry points that have no home in the workspace tree (automations, add project, options, settings). */
export function SidebarFooter(p: SidebarFooterProps) {
  const [optionsOpen, setOptionsOpen] = useState(false);
  return (
    <div className="relative shrink-0 border-t border-neutral-200/80 px-2 py-1.5 dark:border-white/[0.07]">
      {p.error ? (
        <button
          type="button"
          onClick={p.onRefresh}
          className="mb-1 flex w-full items-center gap-1.5 rounded-md bg-red-500/10 px-2 py-1 text-left text-[11px] text-red-600 dark:text-red-400"
        >
          <RefreshCw size={11} className="shrink-0" />
          <span className="min-w-0 truncate">{p.error} — retry</span>
        </button>
      ) : null}
      <div className="flex items-center gap-0.5">
        <button type="button" onClick={p.onAutomations} aria-current={p.automationsActive} className={clsx(BTN, p.automationsActive && 'bg-neutral-200/70 text-neutral-900 dark:bg-white/10 dark:text-neutral-100')}>
          <Timer size={13} />
          Automations
        </button>
        <div className="flex-1" />
        <button type="button" onClick={p.onAddProject} aria-label="Add project" title="Add project" className={BTN}>
          <FolderPlus size={13} />
        </button>
        <button type="button" onClick={() => setOptionsOpen((o) => !o)} aria-label="Sidebar options" title="Sidebar options" aria-expanded={optionsOpen} className={BTN}>
          <ListFilter size={13} />
        </button>
        <button type="button" onClick={p.onOpenSettings} aria-label="Settings" title="Settings" className={BTN}>
          <Settings size={13} />
        </button>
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
