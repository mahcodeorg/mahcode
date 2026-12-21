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
}

/** Single split-pane group: a `TabStrip` above the active tab or empty placeholder (§5.3). */
export function TabGroupView({
  group,
  tabs,
  sessionStates,
  tabTitles,
  onActivateTab,
  onCloseTab,
  onNewTab,
  onReorderTab,
  onSplitTab,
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
        'flex h-full min-h-0 min-w-0 flex-1 flex-col bg-white dark:bg-[#171717]',
        active ? 'ring-1 ring-inset ring-blue-500/30 dark:ring-blue-400/25' : '',
      ]
        .filter(Boolean)
        .join(' ')}
    >
      <TabStrip
        group={group}
        tabs={tabs}
        sessionStates={sessionStates}
        tabTitles={tabTitles}
        onActivateTab={onActivateTab}
        onCloseTab={onCloseTab}
        onNewTab={onNewTab}
        onReorderTab={onReorderTab}
        onSplitTab={onSplitTab}
      />
      <div className="relative flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden">
        {activeTab ? (
          renderTab(activeTab)
        ) : (
          <div className="flex h-full flex-col items-center justify-center gap-3 px-6 text-center text-neutral-500 dark:text-neutral-400">
            <p className="text-sm font-medium text-neutral-600 dark:text-neutral-300">
              No open tab
            </p>
            <p className="max-w-xs text-xs text-neutral-500 dark:text-neutral-500">
              Select a session or open a new tab in this pane.
            </p>
            {onNewTab ? (
              <button
                type="button"
                onClick={() => onNewTab(group.id)}
                className="inline-flex items-center gap-1.5 rounded-md border border-neutral-200 bg-neutral-50 px-3 py-1.5 text-xs font-medium text-neutral-700 transition-colors hover:bg-neutral-100 hover:text-neutral-950 dark:border-white/10 dark:bg-white/[0.04] dark:text-neutral-200 dark:hover:bg-white/10"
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
