import { FileDiff, FileText, MessageSquare, PenLine, Plus, Terminal, X } from 'lucide-react';
import { useRef, useState, type ReactNode } from 'react';
import { EngineIcon } from '../ui/EngineIcon';
import { Menu, MenuItem } from '../ui/Menu';
import type { NewTabOption } from './newTabOptions';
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
  /** Window controls drawn before the tabs (top-left pane only). */
  leading?: ReactNode;
  /** Window controls drawn after the tabs (top-right pane only). */
  trailing?: ReactNode;
  /** When set, "+" opens a menu of these instead of calling `onNewTab` directly. */
  newTabOptions?: readonly NewTabOption[];
  onNewTabOption?: (groupId: string, option: NewTabOption) => void;
  /** Unsent new-session draft shown as a transient, active tab at the end. */
  draftTab?: { label: string; onClose: () => void } | null;
  /** Phone layout keeps the original, smaller strip. */
  compact?: boolean;
}

function tabIcon(tab: LayoutTab, sessionState?: SessionUiState) {
  if (tab.kind === 'session') {
    return <AgentStatusMark state={sessionState ?? 'idle'} size={13} />;
  }
  if (tab.kind === 'terminal') {
    return <Terminal size={13} className="shrink-0 text-muted" />;
  }
  if (tab.kind === 'diff') {
    return <FileDiff size={13} className="shrink-0 text-muted" />;
  }
  if (tab.kind === 'file') {
    return <FileText size={13} className="shrink-0 text-muted" />;
  }
  return <MessageSquare size={13} className="shrink-0 text-muted" />;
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
  leading,
  trailing,
  newTabOptions,
  onNewTabOption,
  draftTab,
  compact = false,
}: TabStripProps) {
  const [menu, setMenu] = useState<{ tabId: string; x: number; y: number } | null>(null);
  const [addOpen, setAddOpen] = useState(false);
  const addRef = useRef<HTMLButtonElement>(null);
  const withMenu = Boolean(newTabOptions && newTabOptions.length > 0 && onNewTabOption);
  return (
    <div className={['flex shrink-0 items-center border-b border-border bg-shell', compact ? 'h-9' : 'h-11'].join(' ')}>
    {leading ? <div className="flex shrink-0 items-center gap-0.5 pl-1.5">{leading}</div> : null}
    <div
      role="tablist"
      onDragOver={(e) => onReorderTab && e.preventDefault()}
      onDrop={(e) => {
        const draggedId = e.dataTransfer.getData('application/x-mahcode-tab-id');
        if (onReorderTab && draggedId) onReorderTab(draggedId, group.id, group.tab_ids.length);
      }}
      className="flex h-full min-w-0 flex-1 items-center gap-0.5 overflow-x-auto px-1.5"
    >
      {group.tab_ids.map((tabId, index) => {
        const tab = tabs[tabId];
        if (!tab) return null;
        const active = !draftTab && group.active_tab_id === tabId;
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
              'group flex shrink-0 cursor-pointer items-center rounded-md transition-colors',
              compact ? 'h-7 max-w-[200px] gap-1.5 px-2 text-[12px]' : 'h-8 max-w-[240px] gap-2 px-2.5 text-[13px]',
              active
                ? 'bg-surface text-fg shadow-xs'
                : 'text-muted hover:bg-fg/5 hover:text-fg',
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
              className="ml-0.5 rounded p-0.5 text-faint opacity-0 transition-opacity hover:text-fg group-hover:opacity-100 hover:bg-fg/10"
            >
              <X size={11} />
            </button>
          </div>
        );
      })}
      {draftTab ? (
        <div role="tab" aria-selected className="group flex h-8 max-w-[240px] shrink-0 items-center gap-2 rounded-md bg-surface px-2.5 text-[13px] text-fg shadow-xs">
          <PenLine size={13} className="shrink-0 text-muted" />
          <span className="truncate italic">{draftTab.label}</span>
          <button
            type="button"
            aria-label="Discard new session"
            onClick={draftTab.onClose}
            className="ml-0.5 rounded p-0.5 text-faint hover:bg-fg/10 hover:text-fg"
          >
            <X size={11} />
          </button>
        </div>
      ) : null}
      {onNewTab || withMenu ? (
        <button
          ref={addRef}
          type="button"
          aria-label="New tab"
          aria-haspopup={withMenu ? 'menu' : undefined}
          aria-expanded={withMenu ? addOpen : undefined}
          onClick={() => (withMenu ? setAddOpen((v) => !v) : onNewTab?.(group.id))}
          className="ml-1 inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-muted transition-colors hover:text-fg hover:bg-fg/10"
        >
          <Plus size={15} />
        </button>
      ) : null}
      {addOpen && withMenu ? (
        <Menu anchorRef={addRef} onClose={() => setAddOpen(false)} label="New tab" align="start" width={210}>
          {newTabOptions!.map((option) => (
            <MenuItem
              key={option.id}
              icon={
                option.kind === 'terminal' ? (
                  <Terminal className="h-4 w-4" />
                ) : option.engine ? (
                  <EngineIcon engine={option.engine} className="h-4 w-4" />
                ) : (
                  <MessageSquare className="h-4 w-4" />
                )
              }
              onSelect={() => {
                setAddOpen(false);
                onNewTabOption!(group.id, option);
              }}
            >
              {option.label}
            </MenuItem>
          ))}
        </Menu>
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
    {trailing ? <div className="flex shrink-0 items-center gap-1 pr-1.5 pl-1">{trailing}</div> : null}
    </div>
  );
}
