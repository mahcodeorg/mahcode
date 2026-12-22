import { MessageSquare, PenLine, Pin, Plus, Terminal, X } from 'lucide-react';
import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import { EngineIcon, type ExternalEngine } from '../ui/EngineIcon';
import { Menu, MenuItem } from '../ui/Menu';
import type { NewTabOption } from './newTabOptions';
import type { LayoutTab, PinnedTabItem, TabGroup, TabKind } from '../../api/uiState';
import type { SessionUiState } from '../../api/workspaces';
import {
  PINNED_TAB_DRAG_TYPE,
  SESSION_DRAG_TYPE,
  isTabPinned,
  tabKindLabel,
} from '../../tabs/pinnedTabs';
import {
  PinnedTabButton,
  isLeavingContainer,
  renderTabKindIcon,
  useSessionDragState,
} from './PinnedTabButton';
import { TabContextMenu } from './TabContextMenu';

export interface TabStripProps {
  group: TabGroup;
  tabs: Readonly<Record<string, LayoutTab>>;
  sessionStates?: ReadonlyMap<string, SessionUiState>;
  tabTitles?: ReadonlyMap<string, string>;
  /** Subtle workspace/project indicator shown on tabs (keyed by session id). */
  tabSubtitles?: ReadonlyMap<string, string>;
  /** Full tooltip text (keyed by session id). */
  tabTooltips?: ReadonlyMap<string, string>;
  /** Bot avatar icon string keyed by bot session id. */
  tabBotIcons?: ReadonlyMap<string, string>;
  /** External CLI engine key keyed by session id. */
  tabEngines?: ReadonlyMap<string, ExternalEngine>;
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
  /** Server-synced pinned tabs rendered on the left side of the strip. */
  pinnedTabs?: readonly PinnedTabItem[];
  /** Currently active session id (highlights matching pinned session tab). */
  activeSessionId?: string | null;
  /** Currently active view kind (e.g. `memories`, `automations`). */
  activeViewKind?: TabKind | null;
  /** Show the single preview-slot behavior (hides legacy accumulated session tabs). */
  previewSlot?: boolean;
  onActivatePinnedTab?: (item: PinnedTabItem) => void;
  onUnpinTab?: (id: string) => void;
  onPinSession?: (sessionId: string, index?: number) => void;
  onPinView?: (kind: 'memories' | 'automations', index?: number) => void;
  onReorderPinnedTab?: (id: string, targetIndex: number) => void;
}

/** Tab bar for a single split-pane group with server-synced pinned tabs and a single preview slot. */
export function TabStrip({
  group,
  tabs,
  sessionStates,
  tabTitles,
  tabSubtitles,
  tabTooltips,
  tabBotIcons,
  tabEngines,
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
  pinnedTabs = [],
  activeSessionId = null,
  activeViewKind = null,
  previewSlot = false,
  onActivatePinnedTab,
  onUnpinTab,
  onPinSession,
  onPinView,
  onReorderPinnedTab,
}: TabStripProps) {
  const [menu, setMenu] = useState<{ tabId: string; x: number; y: number } | null>(null);
  const [addOpen, setAddOpen] = useState(false);
  const [dragOverStrip, setDragOverStrip] = useState(false);
  const [dragOverPinIndex, setDragOverPinIndex] = useState<number | null>(null);
  const dragDepthRef = useRef(0);
  const { active: sessionDragging, clear: clearSessionDrag } = useSessionDragState();
  const clearDragState = useCallback(() => {
    dragDepthRef.current = 0;
    setDragOverStrip(false);
    setDragOverPinIndex(null);
    clearSessionDrag();
  }, [clearSessionDrag]);

  useEffect(() => {
    if (!dragOverStrip && dragOverPinIndex === null && !sessionDragging) return;
    const reset = () => clearDragState();
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') reset();
    };
    window.addEventListener('dragend', reset, true);
    window.addEventListener('drop', reset, true);
    window.addEventListener('blur', reset);
    window.addEventListener('keydown', onKeyDown, true);
    return () => {
      window.removeEventListener('dragend', reset, true);
      window.removeEventListener('drop', reset, true);
      window.removeEventListener('blur', reset);
      window.removeEventListener('keydown', onKeyDown, true);
    };
  }, [dragOverStrip, dragOverPinIndex, sessionDragging, clearDragState]);

  const addRef = useRef<HTMLButtonElement>(null);
  const withMenu = Boolean(newTabOptions && newTabOptions.length > 0 && onNewTabOption);
  const hasPinnedSection = pinnedTabs.length > 0;
  const canDropSession = Boolean(onPinSession);

  // In preview-slot mode, show only:
  // - non-session tabs (terminals, diffs, files, ...)
  // - the single active unpinned session tab (never duplicate pinned tabs or pile up legacy tabs)
  const visibleTabIds = previewSlot
    ? group.tab_ids.filter((tabId) => {
        const tab = tabs[tabId];
        if (!tab) return false;
        if (tab.kind === 'memories' || tab.kind === 'automations') {
          return !isTabPinned(pinnedTabs, tab.kind, tab.ref);
        }
        if (tab.kind !== 'session') return true;
        if (isTabPinned(pinnedTabs, 'session', tab.ref)) return false;
        return tabId === group.active_tab_id;
      })
    : group.tab_ids;

  const menuTab = menu ? tabs[menu.tabId] : undefined;
  const menuPinnedItem =
    menuTab?.kind === 'session' || menuTab?.kind === 'memories' || menuTab?.kind === 'automations'
      ? pinnedTabs.find((p) => p.kind === menuTab.kind && p.ref === menuTab.ref)
      : undefined;

  return (
    <div
      className={[
        'flex shrink-0 items-center border-b border-border bg-shell',
        compact ? 'h-9' : 'h-11',
      ].join(' ')}
    >
      {leading ? <div className="flex shrink-0 items-center gap-0.5 pl-1.5">{leading}</div> : null}
      <div
        role="tablist"
        data-testid="tab-strip-list"
        onDragEnter={(e) => {
          const types = Array.from(e.dataTransfer.types);
          const acceptsTab = Boolean(onReorderTab) && types.includes('application/x-mahcode-tab-id');
          const acceptsPin =
            Boolean(onReorderPinnedTab) && types.includes(PINNED_TAB_DRAG_TYPE);
          const acceptsSession = canDropSession && types.includes(SESSION_DRAG_TYPE);
          if (!acceptsTab && !acceptsPin && !acceptsSession) return;
          dragDepthRef.current += 1;
          if (acceptsSession) setDragOverStrip(true);
        }}
        onDragOver={(e) => {
          const types = Array.from(e.dataTransfer.types);
          const acceptsTab = Boolean(onReorderTab) && types.includes('application/x-mahcode-tab-id');
          const acceptsPin =
            Boolean(onReorderPinnedTab) && types.includes(PINNED_TAB_DRAG_TYPE);
          const acceptsSession = canDropSession && types.includes(SESSION_DRAG_TYPE);
          if (!acceptsTab && !acceptsPin && !acceptsSession) return;
          e.preventDefault();
          e.dataTransfer.dropEffect = 'move';
          if (acceptsSession) setDragOverStrip(true);
        }}
        onDragLeave={(e) => {
          dragDepthRef.current = Math.max(0, dragDepthRef.current - 1);
          if (dragDepthRef.current === 0 || isLeavingContainer(e.currentTarget, e.relatedTarget)) {
            dragDepthRef.current = 0;
            setDragOverStrip(false);
            setDragOverPinIndex(null);
          }
        }}
        onDrop={(e) => {
          clearDragState();
          const draggedSessionId = e.dataTransfer.getData(SESSION_DRAG_TYPE);
          if (draggedSessionId && onPinSession) {
            e.preventDefault();
            onPinSession(draggedSessionId);
            return;
          }
          const draggedPinId = e.dataTransfer.getData(PINNED_TAB_DRAG_TYPE);
          if (draggedPinId && onReorderPinnedTab) {
            e.preventDefault();
            onReorderPinnedTab(draggedPinId, pinnedTabs.length);
            return;
          }
          const draggedId = e.dataTransfer.getData('application/x-mahcode-tab-id');
          if (onReorderTab && draggedId) onReorderTab(draggedId, group.id, group.tab_ids.length);
        }}
        className={[
          'flex h-full min-w-0 flex-1 items-center gap-1 overflow-x-auto px-1.5 transition-colors',
          canDropSession && sessionDragging ? 'bg-accent/[0.04]' : '',
          dragOverStrip ? 'bg-accent/[0.09] ring-1 ring-inset ring-accent/60' : '',
        ]
          .filter(Boolean)
          .join(' ')}
      >
        {pinnedTabs.map((item, index) => {
          const isActive =
            !draftTab &&
            (item.kind === 'session'
              ? !activeViewKind &&
                (activeSessionId === item.ref ||
                  (activeSessionId === null &&
                    group.active_tab_id !== null &&
                    tabs[group.active_tab_id]?.kind === 'session' &&
                    tabs[group.active_tab_id]?.ref === item.ref))
              : activeViewKind === item.kind);
          const label =
            (item.kind === 'session' ? tabTitles?.get(item.ref) : undefined) ||
            item.title ||
            tabKindLabel(item.kind);
          const sessionState =
            item.kind === 'session' ? sessionStates?.get(item.ref) : undefined;
          return (
            <PinnedTabButton
              key={item.id}
              item={item}
              index={index}
              active={isActive}
              label={label}
              subtitle={item.kind === 'session' ? tabSubtitles?.get(item.ref) : undefined}
              tooltip={item.kind === 'session' ? tabTooltips?.get(item.ref) : undefined}
              sessionState={sessionState}
              botIcon={item.kind === 'session' ? tabBotIcons?.get(item.ref) : undefined}
              engine={item.kind === 'session' ? tabEngines?.get(item.ref) : undefined}
              compact={compact}
              dropHighlight={dragOverPinIndex === index}
              onActivate={(t) => onActivatePinnedTab?.(t)}
              onUnpin={onUnpinTab}
              onDragOverIndex={setDragOverPinIndex}
              onDropComplete={clearDragState}
              onReorderPinnedTab={onReorderPinnedTab}
              onPinSession={onPinSession}
            />
          );
        })}

        {canDropSession && sessionDragging ? (
          <div
            data-testid="pin-drop-indicator"
            className="flex h-7 shrink-0 items-center gap-1 rounded-md border border-dashed border-accent/60 bg-accent/[0.06] px-2 text-[11px] font-medium text-accent"
          >
            <Pin size={11} />
            Drop to pin
          </div>
        ) : null}

        {hasPinnedSection && (visibleTabIds.length > 0 || draftTab) ? (
          <span aria-hidden="true" className="mx-0.5 h-4 w-px shrink-0 bg-border/70" />
        ) : null}

        {visibleTabIds.map((tabId, index) => {
          const tab = tabs[tabId];
          if (!tab) return null;
          const active = !draftTab && group.active_tab_id === tabId;
          const label = tab.title || tabTitles?.get(tab.ref) || tab.ref;
          const subtitle = tab.kind === 'session' ? tabSubtitles?.get(tab.ref) : undefined;
          const tooltip =
            (tab.kind === 'session' ? tabTooltips?.get(tab.ref) : undefined) ??
            (subtitle ? `${label} · ${subtitle}` : label);
          const sessionState = tab.kind === 'session' ? sessionStates?.get(tab.ref) : undefined;
          const isPreview = previewSlot && tab.kind === 'session';
          const canPin = isPreview && Boolean(onPinSession);

          return (
            <div
              key={tabId}
              role="tab"
              aria-selected={active}
              data-preview={isPreview ? 'true' : undefined}
              title={isPreview ? `${tooltip} (preview — drag or pin to keep)` : tooltip}
              draggable={Boolean(onReorderTab)}
              onDragStart={(e) => {
                e.dataTransfer.setData('application/x-mahcode-tab-id', tabId);
                if (tab.kind === 'session') {
                  e.dataTransfer.setData(SESSION_DRAG_TYPE, tab.ref);
                }
                e.dataTransfer.effectAllowed = 'move';
              }}
              onDragEnd={clearDragState}
              onDragOver={(e) => {
                if (!onReorderTab) return;
                e.preventDefault();
                e.dataTransfer.dropEffect = 'move';
              }}
              onDrop={(e) => {
                clearDragState();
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
                if (!onSplitTab && !onPinSession && !onPinView) return;
                e.preventDefault();
                setMenu({ tabId, x: e.clientX, y: e.clientY });
              }}
              className={[
                'group flex shrink-0 cursor-pointer items-center rounded-md transition-colors',
                compact
                  ? 'h-7 max-w-[200px] gap-1.5 px-2 text-[12px]'
                  : 'h-8 max-w-[240px] gap-2 px-2.5 text-[13px]',
                isPreview ? 'border border-dashed' : '',
                active
                  ? isPreview
                    ? 'border-border/60 bg-surface text-fg shadow-xs'
                    : 'bg-surface text-fg shadow-xs'
                  : isPreview
                    ? 'border-transparent text-muted hover:bg-fg/5 hover:text-fg'
                    : 'text-muted hover:bg-fg/5 hover:text-fg',
              ]
                .filter(Boolean)
                .join(' ')}
            >
              {renderTabKindIcon(tab.kind, sessionState, {
                botIcon: tab.kind === 'session' ? tabBotIcons?.get(tab.ref) : undefined,
                engine: tab.kind === 'session' ? tabEngines?.get(tab.ref) : undefined,
              })}
              <span className={['truncate', isPreview ? 'italic' : ''].filter(Boolean).join(' ')}>
                {label}
              </span>
              {subtitle && !compact ? (
                <span className="hidden max-w-[72px] shrink-0 truncate rounded bg-fg/[0.06] px-1 text-[10px] font-normal not-italic text-faint xl:inline">
                  {subtitle}
                </span>
              ) : null}
              {canPin ? (
                <button
                  type="button"
                  aria-label={`Pin ${label}`}
                  title="Pin tab"
                  onClick={(e) => {
                    e.stopPropagation();
                    onPinSession!(tab.ref);
                  }}
                  className="ml-0.5 rounded p-0.5 text-faint opacity-70 transition-opacity hover:bg-fg/10 hover:text-fg group-hover:opacity-100"
                >
                  <Pin size={11} />
                </button>
              ) : null}
              <button
                type="button"
                aria-label={`Close ${label}`}
                onClick={(e) => {
                  e.stopPropagation();
                  onCloseTab(tabId);
                }}
                className="rounded p-0.5 text-faint opacity-0 transition-opacity hover:bg-fg/10 hover:text-fg group-hover:opacity-100"
              >
                <X size={11} />
              </button>
            </div>
          );
        })}

        {draftTab ? (
          <div
            role="tab"
            aria-selected
            className="group flex h-8 max-w-[240px] shrink-0 items-center gap-2 rounded-md border border-dashed border-border/60 bg-surface px-2.5 text-[13px] text-fg shadow-xs"
          >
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
            className="ml-1 inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-muted transition-colors hover:bg-fg/10 hover:text-fg"
          >
            <Plus size={15} />
          </button>
        ) : null}

        {addOpen && withMenu ? (
          <Menu
            anchorRef={addRef}
            onClose={() => setAddOpen(false)}
            label="New tab"
            align="start"
            width={210}
          >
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

        {menu && (onSplitTab || onPinSession || onPinView) ? (
          <TabContextMenu
            x={menu.x}
            y={menu.y}
            canSplit={Boolean(onSplitTab) && group.tab_ids.length > 1}
            isPinned={Boolean(menuPinnedItem)}
            onTogglePin={
              menuTab?.kind === 'session' && (onPinSession || onUnpinTab)
                ? () => {
                    if (menuPinnedItem) onUnpinTab?.(menuPinnedItem.id);
                    else onPinSession?.(menuTab.ref);
                  }
                : (menuTab?.kind === 'memories' || menuTab?.kind === 'automations') &&
                    (onPinView || onUnpinTab)
                  ? () => {
                      if (menuPinnedItem) onUnpinTab?.(menuPinnedItem.id);
                      else onPinView?.(menuTab.kind as 'memories' | 'automations');
                    }
                  : undefined
            }
            onSplit={(dir) => onSplitTab?.(menu.tabId, dir)}
            onClose={() => onCloseTab(menu.tabId)}
            onDismiss={() => setMenu(null)}
          />
        ) : null}
      </div>
      {trailing ? (
        <div className="flex shrink-0 items-center gap-1 pl-1 pr-1.5">{trailing}</div>
      ) : null}
    </div>
  );
}
