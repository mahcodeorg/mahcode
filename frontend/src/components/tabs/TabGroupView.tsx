import { Plus } from 'lucide-react';
import type { ReactNode } from 'react';
import type { LayoutTab } from '../../api/uiState';
import { TabStrip, type TabStripProps } from './TabStrip';

export const DESKTOP_SPLIT_BREAKPOINT_PX = 900;

/** Returns `true` when the viewport falls below the desktop split breakpoint (§5.1). */
export function isMobileSinglePane(widthPx: number): boolean {
  return widthPx < DESKTOP_SPLIT_BREAKPOINT_PX;
}

export interface TabGroupViewProps extends TabStripProps {
  /** Whether this tab group currently holds focus. */
  active?: boolean;
  /** Render the active tab's body content. */
  renderTab: (tab: LayoutTab) => ReactNode;
  /** Optional callback fired when this group is interacted with. */
  onFocus?: (groupId: string) => void;
  /** Body of the transient draft tab; replaces the active tab while set. */
  draftBody?: ReactNode;
}

/** Single split-pane group: a `TabStrip` above the active tab or empty placeholder (§5.3). */
export function TabGroupView({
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
  draftBody,
  compact,
  pinnedTabs,
  activeSessionId,
  activeViewKind,
  previewSlot,
  onActivatePinnedTab,
  onUnpinTab,
  onPinSession,
  onPinView,
  onReorderPinnedTab,
  active = false,
  renderTab,
  onFocus,
}: TabGroupViewProps) {
  const activeTab =
    group.active_tab_id !== null ? tabs[group.active_tab_id] : undefined;

  return (
    <section
      data-group-id={group.id}
      data-active={active ? 'true' : 'false'}
      onMouseDown={() => onFocus?.(group.id)}
      className={[
        'flex h-full min-h-0 min-w-0 flex-1 flex-col bg-surface',
        active ? 'ring-1 ring-inset ring-unread/30' : '',
      ]
        .filter(Boolean)
        .join(' ')}
    >
      {!compact ? (
        <TabStrip
          group={group}
          tabs={tabs}
          sessionStates={sessionStates}
          tabTitles={tabTitles}
          tabSubtitles={tabSubtitles}
          tabTooltips={tabTooltips}
          tabBotIcons={tabBotIcons}
          tabEngines={tabEngines}
          onActivateTab={onActivateTab}
          onCloseTab={onCloseTab}
          onNewTab={onNewTab}
          onReorderTab={onReorderTab}
          onSplitTab={onSplitTab}
          leading={leading}
          trailing={trailing}
          newTabOptions={newTabOptions}
          onNewTabOption={onNewTabOption}
          draftTab={draftTab}
          compact={compact}
          pinnedTabs={pinnedTabs}
          activeSessionId={activeSessionId}
          activeViewKind={activeViewKind}
          previewSlot={previewSlot}
          onActivatePinnedTab={onActivatePinnedTab}
          onUnpinTab={onUnpinTab}
          onPinSession={onPinSession}
          onPinView={onPinView}
          onReorderPinnedTab={onReorderPinnedTab}
        />
      ) : null}
      <div className="relative flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden">
        {draftBody ? (
          draftBody
        ) : activeTab ? (
          renderTab(activeTab)
        ) : (
          <div className="flex h-full flex-col items-center justify-center gap-3 px-6 text-center text-muted">
            <p className="text-sm font-medium text-muted">
              No open tab
            </p>
            <p className="max-w-xs text-xs text-faint">
              Select a session or open a new tab in this pane.
            </p>
            {onNewTab ? (
              <button
                type="button"
                onClick={() => onNewTab(group.id)}
                className="inline-flex items-center gap-1.5 rounded-md border border-border bg-raised px-3 py-1.5 text-xs font-medium text-fg transition-colors hover:text-fg hover:bg-fg/10"
              >
                <Plus size={13} />
                New tab
              </button>
            ) : null}
          </div>
        )}
      </div>
    </section>
  );
}
