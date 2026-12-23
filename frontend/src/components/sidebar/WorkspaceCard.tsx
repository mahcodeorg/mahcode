import { ArrowUpRight, GitBranch, MoreHorizontal, Pin, StickyNote } from 'lucide-react';
import { useMemo, useState } from 'react';
import type { SessionRecord } from '../../api/types';
import type { SessionUiState, WorkspaceRecord } from '../../api/workspaces';
import type { WorkspaceNode } from '../../sidebar/workspaceTreeModel';
import { WORKSPACE_DRAG_TYPE } from '../../sidebar/workspaceOrder';
import { mostRecentSession } from '../../workspace/sessionPicking';
import { sessionUiState } from '../../workspace/status';
import { ReorderItem, workspaceDragHandle, type DragReorder } from './ReorderItem';
import { AgentStatusMark } from '../workspace/AgentStatusMark';
import { SectionHeading } from './SectionHeading';
import { SessionMiniRow, type ClickModifiers } from './SessionMiniRow';
import { pinnedFirst } from './sessionOrder';
import { SHOW_LESS_LABEL, showMoreLabel, splitVisible } from './sessionListModel';
import type { MenuPoint } from './sidebarActions';


export interface WorkspaceCardProps {
  workspace: WorkspaceRecord;
  sessions: readonly SessionRecord[];
  state: SessionUiState;
  childWorkspaces?: readonly WorkspaceNode[];
  /** `inline`: no workspace header (the project header shows the branch). */
  variant?: 'inline' | 'section';
  /** Session list expanded past the default cap (controlled; local state when omitted). */
  expanded?: boolean;
  onToggleExpanded?: () => void;
  selected?: boolean;
  activeWorkspaceId?: string | null;
  activeSessionId?: string | null;
  showModels?: boolean;
  onSelectWorkspace?: (workspaceId: string) => void;
  onSelectSession?: (workspaceId: string, sessionId: string, event?: ClickModifiers) => void;
  /** Sessions in the ⌘/Ctrl/shift multi-selection. */
  multiSelectedIds?: ReadonlySet<string>;
  onOpenSessionMenu?: (session: SessionRecord, at: MenuPoint) => void;
  onOpenWorkspaceMenu?: (workspace: WorkspaceRecord, at: MenuPoint) => void;
  onDropSession?: (sessionId: string, targetWorkspaceId: string) => void;
  onOpenInSplit?: (sessionId: string) => void;
  nowMs?: number;
  /** Manual sort: drag to reorder this workspace and its worktrees. */
  reorder?: DragReorder;
}

function gitSummaryTitle(git: NonNullable<WorkspaceRecord['git']>): string {
  const parts = [git.branch ?? 'detached'];
  if (git.insertions > 0 || git.deletions > 0) parts.push(`+${git.insertions}/−${git.deletions}`);
  return parts.join('  ');
}

/** Branch glyph + name + ahead/behind and diff stats; shared by the inline project header and sub-headers. */
export function WorkspaceGitSummary({ git, className = '' }: { git: NonNullable<WorkspaceRecord['git']>; className?: string }) {
  return (
    <span className={`flex min-w-0 items-center gap-1.5 font-mono text-[11px] text-muted ${className}`} data-testid="workspace-git" title={gitSummaryTitle(git)}>
      <span className="flex min-w-0 items-center gap-1" title={git.branch ?? 'detached'}>
        <GitBranch size={11} aria-hidden className="shrink-0 text-faint" />
        <span className="min-w-0 truncate">{git.branch ?? 'detached'}</span>
      </span>
      {git.ahead > 0 ? <span className="shrink-0">↑{git.ahead}</span> : null}
      {git.behind > 0 ? <span className="shrink-0">↓{git.behind}</span> : null}
      {git.insertions > 0 || git.deletions > 0 ? (
        <span className="shrink-0">
          <span className="text-success">+{git.insertions}</span>
          {'/'}
          <span className="text-danger">−{git.deletions}</span>
        </span>
      ) : null}
    </span>
  );
}

/**
 * A workspace's sessions (and worker children) in the project tree (§5.2).
 * `inline` renders no header of its own (the project header carries the branch);
 * `section` adds a compact sub-header. Accepts dropped session rows to move
 * them into this workspace (§4.5).
 */
export function WorkspaceCard({
  workspace,
  sessions,
  state,
  childWorkspaces,
  variant = 'section',
  selected = false,
  activeWorkspaceId = null,
  activeSessionId = null,
  showModels = true,
  expanded: expandedProp,
  onToggleExpanded,
  onSelectWorkspace,
  onSelectSession,
  multiSelectedIds,
  onOpenSessionMenu,
  onOpenWorkspaceMenu,
  onDropSession,
  onOpenInSplit,
  nowMs,
  reorder,
}: WorkspaceCardProps) {
  const [localExpanded, setLocalExpanded] = useState(false);
  const [dragOver, setDragOver] = useState(false);
  const expanded = expandedProp ?? localExpanded;
  const toggleExpanded = onToggleExpanded ?? (() => setLocalExpanded((v) => !v));

  const label = workspace.display_name || workspace.name;
  // Pinned sessions first; the rest keep their recency order.
  const ordered = useMemo(() => pinnedFirst(sessions), [sessions]);
  // What is open or needs a look is never folded away.
  const { visible, hiddenCount, canCollapse } = splitVisible(ordered, expanded, (s) => {
    const rowState = sessionUiState(s);
    return s.id === activeSessionId || (rowState !== 'idle' && rowState !== 'done');
  });
  const git = workspace.git;
  const inline = variant === 'inline';

  return (
    <div
      role="group"
      aria-label={label}
      data-variant={variant}
      onDragOver={(e) => {
        if (!onDropSession || e.dataTransfer.types?.includes(WORKSPACE_DRAG_TYPE)) return;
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
      className={['rounded-lg transition-colors', dragOver ? 'ring-1 ring-faint' : ''].filter(Boolean).join(' ')}
    >
      {inline ? null : (
        <div
          {...workspaceDragHandle(reorder, workspace.id)}
          className={[
            'group/card relative flex cursor-pointer items-center gap-1.5 rounded-md px-2 py-1 transition-colors',
            selected ? 'bg-fg/[0.07]' : 'hover:bg-fg/[0.05]',
          ].join(' ')}
        >
          <AgentStatusMark state={state} size={12} />
          <span className="min-w-0 flex-1 truncate text-[12px] font-medium text-fg" title={label}>
            {label}
          </span>
          {git ? <WorkspaceGitSummary git={git} className="max-w-[55%] shrink" /> : null}
          {workspace.pinned_at ? <Pin size={11} aria-label="Pinned" className="shrink-0 text-faint" /> : null}
          {workspace.note.trim() ? (
            <span title={workspace.note} className="shrink-0 text-faint">
              <StickyNote size={12} />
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
              className="flex h-5 w-5 shrink-0 items-center justify-center rounded text-muted opacity-0 transition-opacity hover:bg-fg/10 hover:text-fg group-hover/card:opacity-100 group-focus-within/card:opacity-100 focus-visible:opacity-100 touch:opacity-100"
            >
              <MoreHorizontal size={13} />
            </button>
          ) : null}
        </div>
      )}

      {visible.length > 0 ? (
        <div className={['flex flex-col gap-px', inline ? '' : 'ml-[7px] mt-px'].join(' ')}>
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
          {hiddenCount > 0 || canCollapse ? (
            <button
              type="button"
              data-testid={canCollapse ? 'sessions-show-less' : 'sessions-show-more'}
              aria-expanded={canCollapse}
              onClick={(e) => {
                e.stopPropagation();
                toggleExpanded();
              }}
              className="rounded py-1 pl-[29px] pr-2 text-left text-[11px] text-muted transition-colors hover:text-fg focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/60"
            >
              {canCollapse ? SHOW_LESS_LABEL : showMoreLabel(hiddenCount)}
            </button>
          ) : null}
        </div>
      ) : null}

      {childWorkspaces && childWorkspaces.length > 0 ? (
        <div className={['mt-1 flex flex-col gap-0.5', inline ? '' : 'pl-3'].join(' ')}>
          {inline ? <SectionHeading label="Worktrees" /> : null}
          {childWorkspaces.map((child) => (
            <ReorderItem key={child.workspace.id} drag={reorder} id={child.workspace.id}>
              <ChildWorkspaceCard
                child={child}
                selected={child.workspace.id === activeWorkspaceId}
                onSelectWorkspace={onSelectWorkspace}
                onOpenWorkspaceMenu={onOpenWorkspaceMenu}
                onOpenInSplit={onOpenInSplit}
                reorder={reorder}
              />
            </ReorderItem>
          ))}
        </div>
      ) : null}
    </div>
  );
}

export interface ChildWorkspaceCardProps {
  child: WorkspaceNode;
  selected?: boolean;
  onSelectWorkspace?: (workspaceId: string) => void;
  onOpenWorkspaceMenu?: (workspace: WorkspaceRecord, at: MenuPoint) => void;
  onOpenInSplit?: (sessionId: string) => void;
  reorder?: DragReorder;
}

/** Compact nested worker workspace card rendered under its parent (§4.8, §5.2). */
export function ChildWorkspaceCard({
  child,
  selected = false,
  onSelectWorkspace,
  onOpenWorkspaceMenu,
  onOpenInSplit,
  reorder,
}: ChildWorkspaceCardProps) {
  const splitSession = onOpenInSplit ? mostRecentSession(child.sessions, child.workspace.id) : null;
  return (
    <div
      role="group"
      aria-label={child.label}
      {...workspaceDragHandle(reorder, child.workspace.id)}
      onClick={(e) => {
        e.stopPropagation();
        onSelectWorkspace?.(child.workspace.id);
      }}
      onContextMenu={(e) => {
        if (!onOpenWorkspaceMenu) return;
        e.preventDefault();
        e.stopPropagation();
        onOpenWorkspaceMenu(child.workspace, { x: e.clientX, y: e.clientY });
      }}
      className={[
        'group/child cursor-pointer rounded-md px-2 py-1 transition-colors',
        selected ? 'bg-shell-accent' : 'hover:bg-fg/5',
      ].join(' ')}
    >
      <div className="flex items-center gap-1.5">
        <AgentStatusMark state={child.state} size={12} />
        <span className="min-w-0 flex-1 truncate text-[12px] font-medium text-fg">
          {child.label}
        </span>
        {reorder && onOpenWorkspaceMenu ? (
          <button
            type="button"
            aria-label={`Actions for ${child.label}`}
            title="Workspace actions"
            onClick={(e) => {
              e.stopPropagation();
              const rect = e.currentTarget.getBoundingClientRect();
              onOpenWorkspaceMenu(child.workspace, { x: rect.left, y: rect.bottom + 2 });
            }}
            className="flex h-5 w-5 shrink-0 items-center justify-center rounded text-muted opacity-0 transition-opacity hover:bg-fg/10 hover:text-fg group-hover/child:opacity-100 group-focus-within/child:opacity-100 focus-visible:opacity-100 touch:opacity-100"
          >
            <MoreHorizontal size={13} />
          </button>
        ) : null}
        {splitSession && onOpenInSplit ? (
          <button
            type="button"
            aria-label="Open worker in split"
            title="Open worker in split"
            onClick={(e) => {
              e.stopPropagation();
              onOpenInSplit(splitSession.id);
            }}
            className="flex h-5 w-5 shrink-0 items-center justify-center rounded text-muted opacity-0 transition-opacity hover:bg-fg/10 hover:text-fg group-hover/child:opacity-100 group-focus-within/child:opacity-100 focus-visible:opacity-100"
          >
            <ArrowUpRight size={12} />
          </button>
        ) : null}
      </div>
      {child.workspace.git ? (
        <div className="mt-0.5 truncate pl-[18px] font-mono text-[11px] text-muted">
          {child.workspace.git.branch ?? 'detached'}
        </div>
      ) : null}
    </div>
  );
}
