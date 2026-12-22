import { Brain, CalendarClock, FileDiff, FileText, MessageSquare, Pin, Terminal, X } from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import type { PinnedTabItem, TabKind } from '../../api/uiState';
import type { SessionUiState } from '../../api/workspaces';
import { PINNED_TAB_DRAG_TYPE, SESSION_DRAG_TYPE, tabKindLabel } from '../../tabs/pinnedTabs';
import { BotAvatar } from '../bots/BotAvatar';
import { EngineIcon, type ExternalEngine } from '../ui/EngineIcon';
import { AgentStatusMark } from '../workspace/AgentStatusMark';

export interface TabKindIconOptions {
  botIcon?: string | null;
  engine?: ExternalEngine | null;
}

export function renderTabKindIcon(
  kind: TabKind,
  sessionState?: SessionUiState,
  options?: TabKindIconOptions,
) {
  if (kind === 'session') {
    if (options?.botIcon) {
      return (
        <BotAvatar
          icon={options.botIcon}
          sizeClass="h-4 w-4"
          roundedClass="rounded-[4px]"
          animate={false}
          className="border-border/40"
        />
      );
    }
    if (options?.engine) {
      return <EngineIcon engine={options.engine} className="h-3.5 w-3.5 shrink-0" />;
    }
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

/** True when a `dragleave` event leaves `currentTarget` rather than entering a descendant. */
export function isLeavingContainer(
  currentTarget: Pick<Element, 'contains'>,
  relatedTarget: EventTarget | null,
): boolean {
  if (!relatedTarget) return true;
  if (typeof Node !== 'undefined' && relatedTarget instanceof Node) {
    return !currentTarget.contains(relatedTarget);
  }
  return true;
}

/**
 * Tracks whether a session (or bot) drag is currently active anywhere in the window.
 * Capture-phase listeners ensure `stopPropagation()` inside drop targets cannot leave
 * drag state stuck; `blur` and `Escape` handle cancelled drags outside the viewport.
 */
export function useSessionDragState(): { active: boolean; clear: () => void } {
  const [active, setActive] = useState(false);
  const clear = useCallback(() => setActive(false), []);
  useEffect(() => {
    const start = (e: DragEvent) => {
      if (e.dataTransfer && Array.from(e.dataTransfer.types).includes(SESSION_DRAG_TYPE)) {
        setActive(true);
      }
    };
    const end = () => setActive(false);
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setActive(false);
    };
    window.addEventListener('dragstart', start, true);
    window.addEventListener('dragend', end, true);
    window.addEventListener('drop', end, true);
    window.addEventListener('blur', end);
    window.addEventListener('keydown', onKeyDown, true);
    return () => {
      window.removeEventListener('dragstart', start, true);
      window.removeEventListener('dragend', end, true);
      window.removeEventListener('drop', end, true);
      window.removeEventListener('blur', end);
      window.removeEventListener('keydown', onKeyDown, true);
    };
  }, []);
  return { active, clear };
}

/** True while a sidebar session row or bot avatar is being dragged anywhere in the window. */
export function useSessionDragActive(): boolean {
  return useSessionDragState().active;
}

export interface PinnedTabButtonProps {
  item: PinnedTabItem;
  index: number;
  active: boolean;
  label: string;
  subtitle?: string;
  tooltip?: string;
  sessionState?: SessionUiState;
  botIcon?: string | null;
  engine?: ExternalEngine | null;
  compact: boolean;
  dropHighlight: boolean;
  onActivate: (item: PinnedTabItem) => void;
  onUnpin?: (id: string) => void;
  onDragOverIndex: (index: number | null) => void;
  onDropComplete?: () => void;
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
  botIcon,
  engine,
  compact,
  dropHighlight,
  onActivate,
  onUnpin,
  onDragOverIndex,
  onDropComplete,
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
      onDragEnd={() => {
        onDragOverIndex(null);
        onDropComplete?.();
      }}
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
      onDragLeave={(e) => {
        if (isLeavingContainer(e.currentTarget, e.relatedTarget)) {
          onDragOverIndex(null);
        }
      }}
      onDrop={(e) => {
        onDragOverIndex(null);
        onDropComplete?.();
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
      {renderTabKindIcon(item.kind, sessionState, { botIcon, engine })}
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
