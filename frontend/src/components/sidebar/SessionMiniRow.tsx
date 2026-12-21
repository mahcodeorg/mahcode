import { MoreHorizontal, Pin } from 'lucide-react';
import type { MouseEvent } from 'react';
import type { SessionRecord } from '../../api/types';
import { sessionUiState } from '../../workspace/status';
import type { MenuPoint } from './sidebarActions';
import { AgentStatusMark } from '../workspace/AgentStatusMark';

export type ClickModifiers = Pick<MouseEvent, 'shiftKey' | 'metaKey' | 'ctrlKey'>;

export interface SessionMiniRowProps {
  session: SessionRecord;
  selected?: boolean;
  showModel?: boolean;
  indented?: boolean;
  /** Part of the multi-selection (⌘/Ctrl/shift-click). */
  multiSelected?: boolean;
  onSelect?: (sessionId: string, event: ClickModifiers) => void;
  /** Open the row's action menu at a screen point (right-click or the "⋯" button). */
  onOpenMenu?: (session: SessionRecord, at: MenuPoint) => void;
  nowMs?: number;
}

export function formatShortAge(iso: string, nowMs: number = Date.now()): string {
  const parsed = Date.parse(iso);
  if (Number.isNaN(parsed)) return '';
  const diffSec = Math.max(0, Math.floor((nowMs - parsed) / 1000));
  if (diffSec < 60) return 'now';
  const mins = Math.floor(diffSec / 60);
  if (mins < 60) return `${mins}m`;
  const hours = Math.floor(mins / 60);
  if (hours < 24) return `${hours}h`;
  const days = Math.floor(hours / 24);
  return `${days}d`;
}

function shortModelLabel(model?: string | null): string | null {
  if (!model) return null;
  const slash = model.lastIndexOf('/');
  return slash >= 0 ? model.slice(slash + 1) : model;
}

/** Compact session row nested under a `WorkspaceCard` (§5.2). */
export function SessionMiniRow({
  session,
  selected = false,
  showModel = true,
  indented = false,
  multiSelected = false,
  onSelect,
  onOpenMenu,
  nowMs,
}: SessionMiniRowProps) {
  const state = sessionUiState({
    status: session.status,
    attention: session.attention,
    unread: session.unread,
  });
  const title = session.title?.trim() || 'Untitled session';
  const model = showModel ? shortModelLabel(session.selected_model) : null;
  const age = formatShortAge(session.updated_at, nowMs);
  const highlighted = selected || multiSelected;

  return (
    <div
      className={[
        'group/row relative flex w-full items-center rounded-md transition-colors',
        indented ? 'pl-3.5' : '',
        multiSelected
          ? 'bg-sky-200/60 text-neutral-950 dark:bg-sky-400/20 dark:text-neutral-100'
          : selected
            ? 'bg-neutral-200/80 text-neutral-950 dark:bg-white/10 dark:text-neutral-100'
            : 'text-neutral-700 hover:bg-neutral-200/50 dark:text-neutral-300 dark:hover:bg-white/5',
      ]
        .filter(Boolean)
        .join(' ')}
      aria-selected={highlighted || undefined}
      onContextMenu={(e) => {
        if (!onOpenMenu) return;
        e.preventDefault();
        e.stopPropagation();
        onOpenMenu(session, { x: e.clientX, y: e.clientY });
      }}
    >
      <button
        type="button"
        draggable
        onDragStart={(e) => {
          e.dataTransfer.setData('application/x-mahcode-session-id', session.id);
          e.dataTransfer.effectAllowed = 'move';
        }}
        onClick={(e) => {
          e.stopPropagation();
          onSelect?.(session.id, e);
        }}
        className="flex min-w-0 flex-1 items-center gap-2 px-1.5 py-1 text-left text-[12px]"
      >
        <AgentStatusMark state={state} size={13} />
        <span className="min-w-0 flex-1 truncate">{title}</span>
        {session.pinned_at ? <Pin size={10} aria-label="Pinned" className="shrink-0 text-neutral-400 dark:text-neutral-500" /> : null}
        {model ? (
          <span className="shrink-0 truncate rounded bg-neutral-200/70 px-1 font-mono text-[10px] text-neutral-600 max-w-[84px] dark:bg-white/10 dark:text-neutral-400">
            {model}
          </span>
        ) : null}
        {age ? (
          <span className="shrink-0 text-[10px] text-neutral-400 group-hover/row:hidden group-focus-within/row:hidden dark:text-neutral-500">
            {age}
          </span>
        ) : null}
      </button>
      {onOpenMenu ? (
        <button
          type="button"
          aria-label={`Actions for ${title}`}
          title="Session actions"
          onClick={(e) => {
            e.stopPropagation();
            const rect = e.currentTarget.getBoundingClientRect();
            onOpenMenu(session, { x: rect.left, y: rect.bottom + 2 });
          }}
          className="mr-1 hidden h-5 w-5 shrink-0 items-center justify-center rounded text-neutral-500 hover:bg-neutral-300/60 hover:text-neutral-900 group-hover/row:flex group-focus-within/row:flex dark:text-neutral-400 dark:hover:bg-white/10 dark:hover:text-neutral-100"
        >
          <MoreHorizontal size={13} />
        </button>
      ) : null}
    </div>
  );
}
