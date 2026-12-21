import { clsx } from 'clsx';
import { Plus, X } from 'lucide-react';
import { useEffect, useRef, type ReactNode, type RefObject } from 'react';
import { isTerminalExited, type TerminalRecord } from '../../api/terminals';

export interface TerminalTabsProps {
  terminals: TerminalRecord[];
  activeTerminalId: string | null;
  /** Touch layout: 48px strip, 36px tabs, high-contrast colors, pinned "+". */
  mobile: boolean;
  editingId: string | null;
  draftTitle: string;
  renameInputRef: RefObject<HTMLInputElement | null>;
  onDraftTitle: (title: string) => void;
  onStartRename: (tab: TerminalRecord) => void;
  onCommitRename: () => void;
  onCancelRename: () => void;
  onSelectTab: (id: string) => void;
  onCreateTab: () => void;
  onCloseTab: (id: string) => void;
  /** Right-aligned actions (history, menu, close overlay). */
  actions: ReactNode;
}

/** Scrolls `child` horizontally into `scroller`'s visible range (no page scroll). */
function revealHorizontally(scroller: HTMLElement, child: HTMLElement): void {
  const left = child.offsetLeft - scroller.offsetLeft;
  const right = left + child.offsetWidth;
  if (left < scroller.scrollLeft) scroller.scrollLeft = Math.max(0, left - 8);
  else if (right > scroller.scrollLeft + scroller.clientWidth) scroller.scrollLeft = right - scroller.clientWidth + 8;
}

export function TerminalTabs({
  terminals,
  activeTerminalId,
  mobile,
  editingId,
  draftTitle,
  renameInputRef,
  onDraftTitle,
  onStartRename,
  onCommitRename,
  onCancelRename,
  onSelectTab,
  onCreateTab,
  onCloseTab,
  actions,
}: TerminalTabsProps) {
  const scrollerRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const scroller = scrollerRef.current;
    if (!scroller || !activeTerminalId) return;
    const child = Array.from(scroller.querySelectorAll<HTMLElement>('[data-tab-id]')).find(
      (el) => el.dataset.tabId === activeTerminalId,
    );
    if (child) revealHorizontally(scroller, child);
  }, [activeTerminalId, terminals.length]);

  const newTab = (
    <button
      type="button"
      onClick={onCreateTab}
      aria-label="New terminal"
      title="New terminal"
      className={clsx(
        'inline-flex shrink-0 items-center justify-center',
        mobile
          ? 'h-9 w-10 rounded-lg border border-white/10 bg-white/[0.06] text-white/90 active:bg-white/20'
          : 'h-7 w-7 rounded-md text-muted hover:bg-raised hover:text-fg',
      )}
    >
      <Plus className={mobile ? 'h-4 w-4' : 'h-3.5 w-3.5'} />
    </button>
  );

  return (
    <div
      data-testid="terminal-tabs"
      className={clsx(
        'flex shrink-0 items-center gap-1 border-b border-white/10',
        mobile ? 'h-12 bg-[#0d0e12] px-1.5' : 'h-10 bg-black/50 px-2',
      )}
    >
      <div
        ref={scrollerRef}
        role="tablist"
        aria-label="Terminals"
        className={clsx(
          'no-scrollbar flex min-w-0 flex-1 items-center gap-1 overflow-x-auto',
          mobile && 'touch-pan-x overscroll-x-contain',
        )}
      >
        {terminals.map((tab) => {
          const active = tab.id === activeTerminalId;
          const exited = isTerminalExited(tab.status);
          return (
            <div
              key={tab.id}
              data-tab-id={tab.id}
              className={clsx(
                'group flex shrink-0 items-center border transition-colors',
                mobile
                  ? 'h-9 max-w-[160px] gap-1 rounded-lg pl-2.5 text-[13px]'
                  : 'h-7 max-w-[180px] gap-1.5 rounded-md px-2 text-xs',
                mobile
                  ? active
                    ? 'border-accent/70 bg-white/[0.14] font-medium text-white'
                    : 'border-white/10 bg-white/[0.03] text-white/70'
                  : active
                    ? 'border-border bg-surface text-fg'
                    : 'border-transparent text-muted hover:bg-raised hover:text-fg',
              )}
            >
              {editingId === tab.id ? (
                <input
                  ref={renameInputRef}
                  value={draftTitle}
                  onChange={(e) => onDraftTitle(e.target.value)}
                  onBlur={onCommitRename}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                      e.preventDefault();
                      onCommitRename();
                    } else if (e.key === 'Escape') {
                      e.preventDefault();
                      onCancelRename();
                    }
                  }}
                  className={clsx(
                    'rounded bg-raised px-1 text-fg outline-none ring-1 ring-accent',
                    mobile ? 'w-28 text-base' : 'w-24 text-xs',
                  )}
                />
              ) : (
                <button
                  type="button"
                  role="tab"
                  aria-selected={active}
                  onClick={() => onSelectTab(tab.id)}
                  onDoubleClick={() => onStartRename(tab)}
                  title={`${tab.title} (double-click to rename)`}
                  className={clsx('flex min-w-0 items-center gap-1.5 truncate text-left', mobile && 'h-full')}
                >
                  <span className={clsx('h-1.5 w-1.5 shrink-0 rounded-full', exited ? 'bg-faint' : 'bg-success')} />
                  <span className="truncate">{tab.title}</span>
                </button>
              )}
              <button
                type="button"
                aria-label={`Close ${tab.title}`}
                onClick={(e) => {
                  e.stopPropagation();
                  onCloseTab(tab.id);
                }}
                className={clsx(
                  mobile
                    ? 'inline-flex h-full w-8 shrink-0 items-center justify-center rounded-r-lg text-white/60 active:bg-white/15'
                    : 'rounded p-0.5 text-faint hover:bg-raised hover:text-fg',
                )}
              >
                <X className={mobile ? 'h-3.5 w-3.5' : 'h-3 w-3'} />
              </button>
            </div>
          );
        })}
        {!mobile && newTab}
      </div>
      {/* On touch the "+" sits outside the scroller so tabs can't push it off-screen. */}
      {mobile && newTab}
      <div className="flex shrink-0 items-center gap-1">{actions}</div>
    </div>
  );
}
