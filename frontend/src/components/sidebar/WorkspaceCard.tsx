import { MoreHorizontal, Pin, StickyNote } from 'lucide-react';
import { useMemo, useState } from 'react';
import type { SessionRecord } from '../../api/types';
import type { SessionUiState, WorkspaceRecord } from '../../api/workspaces';
import { AgentStatusMark } from '../workspace/AgentStatusMark';
import { SessionMiniRow, type ClickModifiers } from './SessionMiniRow';
import { pinnedFirst } from './sessionOrder';
import type { MenuPoint } from './sidebarActions';

const DEFAULT_VISIBLE_SESSIONS = 3;

export interface WorkspaceCardProps {
  workspace: WorkspaceRecord;
  sessions: readonly SessionRecord[];
  state: SessionUiState;
  selected?: boolean;
  activeSessionId?: string | null;
  showModels?: boolean;
  onSelectWorkspace?: (workspaceId: string) => void;
  onSelectSession?: (workspaceId: string, sessionId: string, event?: ClickModifiers) => void;
  /** Sessions in the ⌘/Ctrl/shift multi-selection. */
  multiSelectedIds?: ReadonlySet<string>;
  onOpenSessionMenu?: (session: SessionRecord, at: MenuPoint) => void;
  onOpenWorkspaceMenu?: (workspace: WorkspaceRecord, at: MenuPoint) => void;
  onDropSession?: (sessionId: string, targetWorkspaceId: string) => void;
  nowMs?: number;
}

/**
 * Sidebar card representing a project workspace and up to 3 session rows (§5.2).
 * Accepts dropped session rows to move them into this workspace (§4.5).
 */
export function WorkspaceCard({
  workspace,
  sessions,
  state,
  selected = false,
  activeSessionId = null,
  showModels = true,
  onSelectWorkspace,
  onSelectSession,
  multiSelectedIds,
  onOpenSessionMenu,
  onOpenWorkspaceMenu,
  onDropSession,
  nowMs,
}: WorkspaceCardProps) {
  const [expanded, setExpanded] = useState(false);
  const [dragOver, setDragOver] = useState(false);

  const label = workspace.display_name || workspace.name;
  // Pinned sessions first; the rest keep their recency order.
  const ordered = useMemo(() => pinnedFirst(sessions), [sessions]);
  const visible = expanded ? ordered : ordered.slice(0, DEFAULT_VISIBLE_SESSIONS);
  const hiddenCount = Math.max(0, ordered.length - visible.length);
  const git = workspace.git;

  return (
    <div
      role="group"
      aria-label={label}
      onDragOver={(e) => {
        if (!onDropSession) return;
        e.preventDefault();
        e.dataTransfer.dropEffect = 'move';
        if (!dragOver) setDragOver(true);
      }}
      onDragLeave={() => {
        if (dragOver) setDragOver(false);
      }}
      onDrop={(e) => {
        setDragOver(false);
        if (!onDropSession) return;
        const sessionId = e.dataTransfer.getData('application/x-mahcode-session-id');
        if (sessionId) {
          e.preventDefault();
          onDropSession(sessionId, workspace.id);
        }
      }}
      onClick={() => onSelectWorkspace?.(workspace.id)}
      onContextMenu={(e) => {
        if (!onOpenWorkspaceMenu) return;
        e.preventDefault();
        onOpenWorkspaceMenu(workspace, { x: e.clientX, y: e.clientY });
      }}
      className={[
        'cursor-pointer rounded-[10px] px-2.5 py-2 transition-colors',
        selected
          ? 'bg-neutral-200/80 dark:bg-[#353535]'
          : 'hover:bg-neutral-200/45 dark:hover:bg-[#353535]/60',
        dragOver ? 'ring-1 ring-neutral-500 dark:ring-neutral-400' : '',
      ]
        .filter(Boolean)
        .join(' ')}
    >
      <div className="group/card flex items-center gap-2">
        <AgentStatusMark state={state} size={14} />
        <span className="min-w-0 flex-1 truncate text-[13px] font-medium text-neutral-900 dark:text-neutral-100">
          {label}
        </span>
        {workspace.pinned_at ? <Pin size={11} aria-label="Pinned" className="shrink-0 text-neutral-400 dark:text-neutral-500" /> : null}
        {workspace.note.trim() ? (
          <span title={workspace.note} className="shrink-0 text-neutral-400 dark:text-neutral-500">
            <StickyNote size={12} />
          </span>
        ) : null}
        {workspace.kind === 'primary' ? (
          <span className="shrink-0 rounded px-1.5 py-0.5 text-[10px] font-medium text-neutral-500 bg-neutral-200/80 dark:bg-white/10 dark:text-neutral-400">
            primary
          </span>
        ) : null}
        {onOpenWorkspaceMenu ? (
          <button
            type="button"
            aria-label={`Actions for ${label}`}
            title="Workspace actions"
            onClick={(e) => {
              e.stopPropagation();
              const rect = e.currentTarget.getBoundingClientRect();
              onOpenWorkspaceMenu(workspace, { x: rect.left, y: rect.bottom + 2 });
            }}
            className="hidden h-5 w-5 shrink-0 items-center justify-center rounded text-neutral-500 hover:bg-neutral-300/60 hover:text-neutral-900 group-hover/card:flex focus:flex dark:text-neutral-400 dark:hover:bg-white/10 dark:hover:text-neutral-100"
          >
            <MoreHorizontal size={13} />
          </button>
        ) : null}
      </div>

      {git ? (
        <div className="mt-0.5 flex items-center gap-2 pl-[22px] font-mono text-[11px] text-neutral-500 dark:text-neutral-400">
          <span className="min-w-0 truncate">{git.branch ?? 'detached'}</span>
          {git.ahead > 0 ? <span className="shrink-0">↑{git.ahead}</span> : null}
          {git.behind > 0 ? <span className="shrink-0">↓{git.behind}</span> : null}
          {git.insertions > 0 || git.deletions > 0 ? (
            <span className="shrink-0">
              <span className="text-emerald-700 dark:text-emerald-300">+{git.insertions}</span>
              {'/'}
              <span className="text-red-600 dark:text-red-400">−{git.deletions}</span>
            </span>
          ) : null}
        </div>
      ) : null}

      {visible.length > 0 ? (
        <div className="mt-1.5 flex flex-col gap-0.5 pl-[18px]">
          {visible.map((session) => (
            <SessionMiniRow
              key={session.id}
              session={session}
              selected={session.id === activeSessionId}
              showModel={showModels}
              indented={session.owner_session_id != null}
              multiSelected={multiSelectedIds?.has(session.id) ?? false}
              onOpenMenu={onOpenSessionMenu}
              onSelect={(sid, event) => onSelectSession?.(workspace.id, sid, event)}
              nowMs={nowMs}
            />
          ))}
          {hiddenCount > 0 ? (
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                setExpanded(true);
              }}
              className="px-1.5 py-0.5 text-left text-[11px] text-neutral-500 hover:text-neutral-800 dark:text-neutral-400 dark:hover:text-neutral-200"
            >
              +{hiddenCount} more
            </button>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
