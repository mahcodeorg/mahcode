import { MoreHorizontal, Pin } from 'lucide-react';
import { useRef, type MouseEvent } from 'react';
import { isCombinePausedOrFailed } from '../../api/combine';
import type { SessionRecord } from '../../api/types';
import { sessionUiState } from '../../workspace/status';
import type { MenuPoint } from './sidebarActions';
import { SESSION_DRAG_TYPE } from '../../tabs/pinnedTabs';
import { AgentStatusMark } from '../workspace/AgentStatusMark';
import { EngineIcon, externalEngine } from '../ui/EngineIcon';
import { resolveContextWindow } from '../../session/contextTokens';
import { findModelInfo } from '../../lib/models';
import { SessionCardGauge } from './SessionCardGauge';
import { SessionDetailPopover } from './SessionDetailPopover';
import { useSessionModels } from './SessionModelsContext';
import { buildSessionDetail, contextGauge, shortModelName } from './sessionCardStats';
import { modelFamily } from './sessionCardStyle';
import { useHoverDetail } from './useHoverDetail';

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

/** Relative "last interacted" label: `just now`, `5m ago`, `23h ago`, `5 days ago`, `2 months ago`. */
export function formatAgo(iso: string | null | undefined, nowMs: number = Date.now()): string {
  if (!iso) return '';
  const parsed = Date.parse(iso);
  if (Number.isNaN(parsed)) return '';
  const diffSec = Math.max(0, Math.floor((nowMs - parsed) / 1000));
  if (diffSec < 60) return 'just now';
  const mins = Math.floor(diffSec / 60);
  if (mins < 60) return `${mins}m ago`;
  const hours = Math.floor(mins / 60);
  if (hours < 24) return `${hours}h ago`;
  const days = Math.floor(hours / 24);
  if (days < 30) return days === 1 ? '1 day ago' : `${days} days ago`;
  const months = Math.floor(days / 30);
  if (months < 12) return months === 1 ? '1 month ago' : `${months} months ago`;
  const years = Math.floor(days / 365);
  return years <= 1 ? '1 year ago' : `${years} years ago`;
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
  const models = useSessionModels();
  const rowRef = useRef<HTMLDivElement>(null);
  const hover = useHoverDetail();
  const state = sessionUiState({
    status: session.status,
    attention: session.attention,
    unread: session.unread,
  });
  const quotaBlocked = session.quota_blocked != null;
  const title = session.title?.trim() || 'Untitled session';
  const model = showModel ? shortModelName(session.selected_model) : null;
  // Last interaction: the latest message, falling back to the last row update.
  const lastAt = session.last_message_at ?? session.updated_at;
  const ago = formatAgo(lastAt, nowMs);
  const highlighted = selected || multiSelected;
  // External engines (Antigravity, Claude Code, Codex) lead with their brand icon;
  // the status mark then only shows when it carries signal (not idle/done).
  const engine = externalEngine(session.agent, session.selected_model, session.title);
  const quietState = state === 'idle' || state === 'done';
  // A session whose context is being summarized, handed off, or combined shows
  // what the daemon is doing instead of its usual status mark.
  const activity =
    session.activity ??
    (session.compacting ? 'compacting' : session.combining ? 'combining' : null);
  const combining = activity === 'combining';
  const combinePaused =
    combining &&
    session.combining != null &&
    isCombinePausedOrFailed(session.combining.status);
  const running = session.status === 'running';
  const contextWindow = resolveContextWindow(session.context_window, findModelInfo(models, session.selected_model)?.contextWindowTokens);
  const gauge = contextGauge(session.context_tokens, contextWindow);
  const activityLabel = combining
    ? combinePaused
      ? 'Paused'
      : 'Combining…'
    : activity === 'handoff'
      ? 'Handing off'
      : activity === 'summarizing'
        ? 'Summarizing'
        : activity === 'compacting'
          ? 'Compacting'
          : 'Migrating';

  return (
    <div
      ref={rowRef}
      {...hover.handlers}
      className={[
        'group/row relative flex w-full items-center overflow-hidden rounded-lg transition-colors',
        indented ? 'pl-3.5' : '',
        combining
          ? 'bg-fg/[0.03] text-muted opacity-65'
          : activity
            ? 'session-card-activity bg-progress/10 text-fg'
            : running
              ? 'session-card-running'
              : '',
        multiSelected
          ? 'bg-unread/20 text-fg'
          : selected
            ? 'session-card-selected text-fg'
            : combining
              ? 'hover:bg-fg/[0.04]'
              : 'text-fg hover:bg-fg/[0.06]',
      ]
        .filter(Boolean)
        .join(' ')}
      aria-selected={highlighted || undefined}
      onContextMenu={(e) => {
        hover.handlers.onContextMenu();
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
          e.dataTransfer.setData(SESSION_DRAG_TYPE, session.id);
          e.dataTransfer.effectAllowed = 'move';
        }}
        onClick={(e) => {
          e.stopPropagation();
          onSelect?.(session.id, e);
        }}
        className="flex min-w-0 flex-1 flex-col gap-0.5 px-2 py-1.5 text-left text-[13px] outline-none focus-visible:rounded-lg focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-accent/60"
      >
        <span className="flex min-w-0 items-center gap-2">
          {activity ? (
            <span
              className="spinner-ring h-3 w-3 shrink-0 text-progress"
              role="img"
              aria-label={activityLabel}
              title={activityLabel}
            />
          ) : engine ? (
            <EngineIcon engine={engine} className="h-3.5 w-3.5 shrink-0" />
          ) : quotaBlocked && state === 'failed' ? (
            <span
              className="inline-flex h-[13px] w-[13px] shrink-0 items-center justify-center"
              role="img"
              aria-label="Quota limit"
              title="Quota limit"
            >
              <span className="inline-block h-[7px] w-[7px] rounded-full bg-warn" />
            </span>
          ) : (
            <AgentStatusMark state={state} size={13} />
          )}
          <span className="min-w-0 flex-1 truncate font-medium">{title}</span>
          {activity ? (
            <span className="shimmer-progress shrink-0 text-[10px]" data-testid="session-activity">
              {activityLabel}
            </span>
          ) : null}
          {engine && !quietState && !activity ? (
            quotaBlocked && state === 'failed' ? (
              <span
                className="inline-flex h-[11px] w-[11px] shrink-0 items-center justify-center"
                role="img"
                aria-label="Quota limit"
                title="Quota limit"
              >
                <span className="inline-block h-[6px] w-[6px] rounded-full bg-warn" />
              </span>
            ) : (
              <AgentStatusMark state={state} size={11} />
            )
          ) : null}
          {session.pinned_at ? <Pin size={10} aria-label="Pinned" className="shrink-0 text-faint" /> : null}
        </span>
        {/* Context percentage, model chip and last interaction; created time and token counts
            live in the hover panel. An item that does not fit wraps onto a clipped second row
            and vanishes whole. */}
        <span
          data-testid="session-card-meta"
          className="flex h-[14px] min-w-0 flex-wrap items-center gap-x-2 overflow-hidden pl-[21px] text-[11px] leading-[14px] text-muted"
        >
          <SessionCardGauge gauge={gauge} />
          {model ? (
            <span
              className="model-chip shrink-0 whitespace-nowrap rounded-full px-1.5 text-[10px] font-medium"
              data-testid="session-card-model"
              data-family={modelFamily(session.selected_model)}
            >
              {model}
            </span>
          ) : null}
          {ago ? (
            <span
              className="ml-auto shrink-0 whitespace-nowrap text-faint"
              data-testid="session-card-ago"
              title={`Last interaction: ${new Date(lastAt).toLocaleString()}`}
            >
              {ago}
            </span>
          ) : null}
        </span>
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
      {hover.open ? (
        <SessionDetailPopover
          anchorRef={rowRef}
          detail={buildSessionDetail(session, { contextWindow, nowMs })}
        />
      ) : null}
    </div>
  );
}
