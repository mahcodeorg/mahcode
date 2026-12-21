import { FileDiff, FileText, MessageSquare, Plus, Terminal, X } from 'lucide-react';
import { useState } from 'react';
import type { LayoutTab, TabGroup } from '../../api/uiState';
import type { SessionUiState } from '../../api/workspaces';
import { AgentStatusMark } from '../workspace/AgentStatusMark';
import { TabContextMenu } from './TabContextMenu';

export interface TabStripProps {
  group: TabGroup;
  tabs: Readonly<Record<string, LayoutTab>>;
  sessionStates?: ReadonlyMap<string, SessionUiState>;
  tabTitles?: ReadonlyMap<string, string>;
  onActivateTab: (groupId: string, tabId: string) => void;
  onCloseTab: (tabId: string) => void;
  onNewTab?: (groupId: string) => void;
  onReorderTab?: (tabId: string, targetGroupId: string, index: number) => void;
  /** Split a tab out into a new pane (context menu "Split right/down"). */
  onSplitTab?: (tabId: string, dir: 'row' | 'column') => void;
}

function tabIcon(tab: LayoutTab, sessionState?: SessionUiState) {
  if (tab.kind === 'session') {
    return <AgentStatusMark state={sessionState ?? 'idle'} size={13} />;
  }
  if (tab.kind === 'terminal') {
    return <Terminal size={13} className="shrink-0 text-neutral-500" />;
  }
  if (tab.kind === 'diff') {
    return <FileDiff size={13} className="shrink-0 text-neutral-500" />;
  }
  if (tab.kind === 'file') {
    return <FileText size={13} className="shrink-0 text-neutral-500" />;
  }
  return <MessageSquare size={13} className="shrink-0 text-neutral-500" />;
}

/** Tab bar for a single split-pane group (§5.3). */
export function TabStrip({
  group,
  tabs,
  sessionStates,
  tabTitles,
  onActivateTab,
  onCloseTab,
  onNewTab,
  onReorderTab,
  onSplitTab,
}: TabStripProps) {
  const [menu, setMenu] = useState<{ tabId: string; x: number; y: number } | null>(null);
  return (
    <div
      role="tablist"
      onDragOver={(e) => onReorderTab && e.preventDefault()}
      onDrop={(e) => {
        const draggedId = e.dataTransfer.getData('application/x-mahcode-tab-id');
        if (onReorderTab && draggedId) onReorderTab(draggedId, group.id, group.tab_ids.length);
      }}
      className="flex h-9 shrink-0 items-center gap-0.5 overflow-x-auto border-b border-neutral-200 bg-neutral-100/80 px-1.5 dark:border-white/[0.07] dark:bg-[#2a2a2a]"
    >
      {group.tab_ids.map((tabId, index) => {
        const tab = tabs[tabId];
        if (!tab) return null;
        const active = group.active_tab_id === tabId;
        const label = tab.title || tabTitles?.get(tab.ref) || tab.ref;
        const sessionState = tab.kind === 'session' ? sessionStates?.get(tab.ref) : undefined;

        return (
          <div
            key={tabId}
            role="tab"
            aria-selected={active}
            draggable={Boolean(onReorderTab)}
            onDragStart={(e) => {
              e.dataTransfer.setData('application/x-mahcode-tab-id', tabId);
              e.dataTransfer.effectAllowed = 'move';
            }}
            onDragOver={(e) => {
              if (!onReorderTab) return;
              e.preventDefault();
              e.dataTransfer.dropEffect = 'move';
            }}
            onDrop={(e) => {
              if (!onReorderTab) return;
              const draggedId = e.dataTransfer.getData('application/x-mahcode-tab-id');
              if (draggedId && draggedId !== tabId) {
                e.preventDefault();
                onReorderTab(draggedId, group.id, index);
              }
            }}
            onMouseDown={(e) => {
              if (e.button === 1) {
                e.preventDefault();
                onCloseTab(tabId);
              }
            }}
            onClick={() => onActivateTab(group.id, tabId)}
            onContextMenu={(e) => {
              if (!onSplitTab) return;
              e.preventDefault();
              setMenu({ tabId, x: e.clientX, y: e.clientY });
            }}
            className={[
              'group flex h-7 max-w-[200px] shrink-0 cursor-pointer items-center gap-1.5 rounded-md px-2 text-[12px] transition-colors',
              active
                ? 'bg-white text-neutral-950 shadow-xs dark:bg-[#171717] dark:text-neutral-100'
                : 'text-neutral-600 hover:bg-neutral-200/70 hover:text-neutral-900 dark:text-neutral-400 dark:hover:bg-white/5 dark:hover:text-neutral-200',
            ].join(' ')}
          >
            {tabIcon(tab, sessionState)}
            <span className="truncate">{label}</span>
            <button
              type="button"
              aria-label={`Close ${label}`}
              onClick={(e) => {
                e.stopPropagation();
                onCloseTab(tabId);
              }}
              className="ml-0.5 rounded p-0.5 text-neutral-400 opacity-0 transition-opacity hover:bg-neutral-200 hover:text-neutral-800 group-hover:opacity-100 dark:hover:bg-white/10 dark:hover:text-neutral-100"
            >
              <X size={11} />
            </button>
          </div>
        );
      })}
      {onNewTab ? (
        <button
          type="button"
          aria-label="New tab"
          onClick={() => onNewTab(group.id)}
          className="ml-1 inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-md text-neutral-500 transition-colors hover:bg-neutral-200/80 hover:text-neutral-900 dark:text-neutral-400 dark:hover:bg-white/10 dark:hover:text-neutral-100"
        >
          <Plus size={14} />
        </button>
      ) : null}
      {menu && onSplitTab ? (
        <TabContextMenu
          x={menu.x}
          y={menu.y}
          canSplit={group.tab_ids.length > 1}
          onSplit={(dir) => onSplitTab(menu.tabId, dir)}
          onClose={() => onCloseTab(menu.tabId)}
          onDismiss={() => setMenu(null)}
        />
      ) : null}
    </div>
  );
}
