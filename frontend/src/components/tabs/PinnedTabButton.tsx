import { Brain, CalendarClock, FileDiff, FileText, MessageSquare, Pin, Terminal, X } from 'lucide-react';
import { useEffect, useState } from 'react';
import type { PinnedTabItem, TabKind } from '../../api/uiState';
import type { SessionUiState } from '../../api/workspaces';
import { PINNED_TAB_DRAG_TYPE, SESSION_DRAG_TYPE, tabKindLabel } from '../../tabs/pinnedTabs';
import { AgentStatusMark } from '../workspace/AgentStatusMark';

export function renderTabKindIcon(kind: TabKind, sessionState?: SessionUiState) {
  if (kind === 'session') {
    return <AgentStatusMark state={sessionState ?? 'idle'} size={13} />;
  }
  if (kind === 'terminal') {
    return <Terminal size={13} className="shrink-0 text-muted" />;
  }
  if (kind === 'diff') {
    return <FileDiff size={13} className="shrink-0 text-muted" />;
  }
  if (kind === 'file') {
    return <FileText size={13} className="shrink-0 text-muted" />;
  }
  if (kind === 'memories') {
    return <Brain size={13} className="shrink-0 text-muted" />;
  }
  if (kind === 'automations') {
    return <CalendarClock size={13} className="shrink-0 text-muted" />;
  }
  return <MessageSquare size={13} className="shrink-0 text-muted" />;
}

/** True while a sidebar session row is being dragged anywhere in the document. */
export function useSessionDragActive(): boolean {
  const [active, setActive] = useState(false);
  useEffect(() => {
    const start = (e: DragEvent) => {
      if (e.dataTransfer && Array.from(e.dataTransfer.types).includes(SESSION_DRAG_TYPE)) {
        setActive(true);
      }
    };
    const end = () => setActive(false);
    document.addEventListener('dragstart', start);
    document.addEventListener('dragend', end);
    document.addEventListener('drop', end);
    return () => {
      document.removeEventListener('dragstart', start);
      document.removeEventListener('dragend', end);
      document.removeEventListener('drop', end);
    };
  }, []);
  return active;
}

export interface PinnedTabButtonProps {
  item: PinnedTabItem;
  index: number;
  active: boolean;
  label: string;
  subtitle?: string;
  tooltip?: string;
  sessionState?: SessionUiState;
  compact: boolean;
  dropHighlight: boolean;
  onActivate: (item: PinnedTabItem) => void;
  onUnpin?: (id: string) => void;
  onDragOverIndex: (index: number | null) => void;
  onReorderPinnedTab?: (id: string, targetIndex: number) => void;
  onPinSession?: (sessionId: string, index?: number) => void;
}

/** Individual pinned tab rendered in the synced pinned section of `TabStrip`. */
export function PinnedTabButton({
  item,
  index,
  active,
  label,
  subtitle,
  tooltip,
  sessionState,
  compact,
  dropHighlight,
  onActivate,
  onUnpin,
  onDragOverIndex,
  onReorderPinnedTab,
  onPinSession,
}: PinnedTabButtonProps) {
  const displayLabel = label || item.title || tabKindLabel(item.kind);
  const titleAttr = tooltip ?? (subtitle ? `${displayLabel} · ${subtitle}` : displayLabel);

  return (
    <div
      role="tab"
      aria-selected={active}
      data-pinned="true"
      data-tab-kind={item.kind}
      data-pinned-tab-id={item.id}
      title={titleAttr}
      draggable={Boolean(onReorderPinnedTab)}
      onDragStart={(e) => {
        e.dataTransfer.setData(PINNED_TAB_DRAG_TYPE, item.id);
        e.dataTransfer.effectAllowed = 'move';
      }}
      onDragEnd={() => onDragOverIndex(null)}
      onDragOver={(e) => {
        const types = Array.from(e.dataTransfer.types);
        const canAccept =
          (onReorderPinnedTab && types.includes(PINNED_TAB_DRAG_TYPE)) ||
          (onPinSession && types.includes(SESSION_DRAG_TYPE));
        if (!canAccept) return;
        e.preventDefault();
        e.stopPropagation();
        e.dataTransfer.dropEffect = 'move';
        onDragOverIndex(index);
      }}
      onDrop={(e) => {
        onDragOverIndex(null);
        const draggedPinId = e.dataTransfer.getData(PINNED_TAB_DRAG_TYPE);
        if (draggedPinId && onReorderPinnedTab) {
          e.preventDefault();
          e.stopPropagation();
          if (draggedPinId !== item.id) onReorderPinnedTab(draggedPinId, index);
          return;
        }
        const draggedSessionId = e.dataTransfer.getData(SESSION_DRAG_TYPE);
        if (draggedSessionId && onPinSession) {
          e.preventDefault();
          e.stopPropagation();
          onPinSession(draggedSessionId, index);
        }
      }}
      onMouseDown={(e) => {
        if (e.button === 1 && onUnpin) {
          e.preventDefault();
          onUnpin(item.id);
        }
      }}
      onClick={() => onActivate(item)}
      className={[
        'group/pin relative flex shrink-0 cursor-pointer items-center rounded-md border transition-colors',
        compact
          ? 'h-7 max-w-[180px] gap-1.5 px-2 text-[12px]'
          : 'h-8 max-w-[220px] gap-1.5 px-2.5 text-[13px]',
        active
          ? 'border-border/80 bg-surface text-fg shadow-xs'
          : 'border-border/40 bg-fg/[0.03] text-muted hover:border-border/70 hover:bg-fg/[0.07] hover:text-fg',
        dropHighlight ? 'border-l-2 border-l-accent' : '',
      ]
        .filter(Boolean)
        .join(' ')}
    >
      {renderTabKindIcon(item.kind, sessionState)}
      <span className="truncate font-medium">{displayLabel}</span>
      {subtitle && !compact ? (
        <span className="hidden max-w-[72px] shrink-0 truncate rounded bg-fg/[0.06] px-1 text-[10px] font-normal text-faint xl:inline">
          {subtitle}
        </span>
      ) : null}
      {onUnpin ? (
        <span className="ml-0.5 flex h-4 w-4 shrink-0 items-center justify-center">
          <Pin
            size={10}
            aria-hidden="true"
            className="text-faint transition-opacity group-hover/pin:hidden"
          />
          <button
            type="button"
            aria-label={`Unpin ${displayLabel}`}
            title={`Unpin ${displayLabel}`}
            onClick={(e) => {
              e.stopPropagation();
              onUnpin(item.id);
            }}
            className="hidden h-4 w-4 items-center justify-center rounded text-faint hover:bg-fg/10 hover:text-fg group-hover/pin:inline-flex"
          >
            <X size={11} />
          </button>
        </span>
      ) : (
        <Pin size={10} aria-hidden="true" className="ml-0.5 shrink-0 text-faint" />
      )}
    </div>
  );
}
