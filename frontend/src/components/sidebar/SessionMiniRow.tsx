import { MoreHorizontal, Pin } from 'lucide-react';
import type { MouseEvent } from 'react';
import type { SessionRecord } from '../../api/types';
import { sessionUiState } from '../../workspace/status';
import type { MenuPoint } from './sidebarActions';
import { AgentStatusMark } from '../workspace/AgentStatusMark';
import { EngineIcon, externalEngine } from '../ui/EngineIcon';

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
  // External engines (Antigravity, Claude Code, Codex) lead with their brand icon;
  // the status mark then only shows when it carries signal (not idle/done).
  const engine = externalEngine(session.agent, session.selected_model, session.title);
  const quietState = state === 'idle' || state === 'done';
  // A session whose context is being summarized or handed off shows what the
  // daemon is doing instead of its usual status mark.
  const activity = session.activity ?? null;
  const activityLabel = activity === 'handoff' ? 'Handing off' : activity === 'summarizing' ? 'Summarizing' : 'Migrating';

  return (
    <div
      className={[
        'group/row relative flex w-full items-center rounded-md transition-colors',
        indented ? 'pl-3.5' : '',
        activity ? 'bg-progress/10 text-fg' : '',
        multiSelected
          ? 'bg-unread/20 text-fg'
          : selected
            ? 'bg-fg/10 text-fg'
            : 'text-fg hover:bg-fg/5',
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
        {activity ? (
          <span
            className="spinner-ring h-3 w-3 shrink-0 text-progress"
            role="img"
            aria-label={activityLabel}
            title={activityLabel}
          />
        ) : engine ? (
          <EngineIcon engine={engine} className="h-3.5 w-3.5 shrink-0" />
        ) : (
          <AgentStatusMark state={state} size={13} />
        )}
        <span className="min-w-0 flex-1 truncate">{title}</span>
        {activity ? (
          <span className="shimmer-progress shrink-0 text-[10px]" data-testid="session-activity">
            {activityLabel}
          </span>
        ) : null}
        {engine && !quietState && !activity ? <AgentStatusMark state={state} size={11} /> : null}
        {session.pinned_at ? <Pin size={10} aria-label="Pinned" className="shrink-0 text-faint" /> : null}
        {model ? (
          <span className="shrink-0 truncate rounded bg-fg/10 px-1 font-mono text-[10px] text-muted max-w-[84px]">
            {model}
          </span>
        ) : null}
        {age && !activity ? (
          <span className="shrink-0 text-[10px] text-faint group-hover/row:hidden group-focus-within/row:hidden">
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
          className="mr-1 hidden h-5 w-5 shrink-0 items-center justify-center rounded text-muted hover:bg-fg/10 hover:text-fg group-hover/row:flex group-focus-within/row:flex"
        >
          <MoreHorizontal size={13} />
        </button>
      ) : null}
    </div>
  );
}
