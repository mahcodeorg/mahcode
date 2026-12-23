import { useState } from 'react';
import type { BotView } from '../../api/bots';
import type { ProjectRecord, SessionRecord } from '../../api/types';
import type { WorkspaceRecord } from '../../api/workspaces';
import type { SidebarGroup } from '../../sidebar/workspaceTreeModel';
import type { ClickModifiers } from './SessionMiniRow';
import type { MenuPoint } from './sidebarActions';
import { PROJECT_DRAG_TYPE, dropModeFromOffset, planProjectDrop, type ProjectDropMode } from '../../sidebar/projectReorder';
import { ProjectGroupSection } from './ProjectGroupSection';
import type { OrderMove } from '../../sidebar/order';
import { useDragReorder } from './useDragReorder';
import { workspaceSiblings } from './workspaceSiblings';
import type { ProjectOrderChange } from './sidebarActions';

export interface SidebarGroupsProps {
  groups: readonly SidebarGroup[];
  collapsed: ReadonlySet<string>;
  showModels: boolean;
  /** The sidebar's shared clock, for every row's "5m ago". */
  nowMs?: number;
  activeWorkspaceId?: string | null;
  activeSessionId?: string | null;
  multiSelectedIds?: ReadonlySet<string>;
  onToggleCollapsed?: (key: string) => void;
  onSelectWorkspace?: (workspaceId: string) => void;
  onSelectSession?: (workspaceId: string, sessionId: string, event?: ClickModifiers) => void;
  onOpenProjectMenu?: (project: ProjectRecord, at: MenuPoint) => void;
  onOpenSessionMenu?: (session: SessionRecord, at: MenuPoint) => void;
  onOpenWorkspaceMenu?: (workspace: WorkspaceRecord, at: MenuPoint) => void;
  onDropSession?: (sessionId: string, targetWorkspaceId: string) => void;
  onNewWorkspace?: (projectId?: string) => void;
  /** Persist a drag-and-drop reorder / nesting of project groups. */
  onReorderProjects?: (changes: readonly ProjectOrderChange[]) => void;
  onOpenInSplit?: (sessionId: string) => void;
  /** Persist a workspace move; present only under the manual sort. */
  onMoveWorkspace?: (move: OrderMove) => void;
  /** Another host's tree: no "new workspace" affordance. */
  readOnly?: boolean;
  /** Project Bots grouped by project id. */
  botsByProject?: ReadonlyMap<string, readonly BotView[]>;
  /** Map from bot `session_id` to count of running managed worker sessions. */
  runningManagedByBot?: ReadonlyMap<string, number>;
  compactingSessionIds?: ReadonlySet<string>;
  /** Each bot's own session record, keyed by session id. */
  botSessionsById?: ReadonlyMap<string, SessionRecord>;
  onSelectBot?: (bot: BotView) => void;
  onCreateBot?: (projectId: string) => void;
  onNewSession?: (projectId: string) => void;
}

export interface ProjectDropState {
  targetId: string;
  mode: ProjectDropMode;
}

/** Project groups with their workspace cards (one host's tree). */
export function SidebarGroups(props: SidebarGroupsProps) {
  const { groups, onReorderProjects } = props;
  const [dragId, setDragId] = useState<string | null>(null);
  const [drop, setDrop] = useState<ProjectDropState | null>(null);
  const siblings = workspaceSiblings(groups);
  const workspaceDrag = useDragReorder({
    ids: siblings.flat(),
    onMove: (move) => props.onMoveWorkspace?.(move),
    canDrop: (dragged, target) => siblings.some((ids) => ids.includes(dragged) && ids.includes(target)),
  });
  const reorderable = onReorderProjects != null && !props.readOnly && groups.some((g) => g.project);

  const dnd = reorderable
    ? {
        dragId,
        drop,
        onDragStart: (projectId: string, e: React.DragEvent) => {
          e.dataTransfer.setData(PROJECT_DRAG_TYPE, projectId);
          e.dataTransfer.effectAllowed = 'move';
          setDragId(projectId);
        },
        onDragEnd: () => {
          setDragId(null);
          setDrop(null);
        },
        onDragOver: (targetId: string, canNest: boolean, e: React.DragEvent<HTMLElement>) => {
          if (!dragId || dragId === targetId) return;
          const rect = e.currentTarget.getBoundingClientRect();
          const mode = dropModeFromOffset(e.clientY - rect.top, rect.height, canNest);
          if (planProjectDrop(groups, dragId, targetId, mode).length === 0) {
            if (drop) setDrop(null);
            return;
          }
          e.preventDefault();
          e.dataTransfer.dropEffect = 'move';
          if (drop?.targetId !== targetId || drop.mode !== mode) setDrop({ targetId, mode });
        },
        onDrop: (targetId: string, e: React.DragEvent) => {
          const id = dragId ?? e.dataTransfer.getData(PROJECT_DRAG_TYPE);
          const mode = drop?.targetId === targetId ? drop.mode : null;
          setDragId(null);
          setDrop(null);
          if (!id || !mode) return;
          e.preventDefault();
          const changes = planProjectDrop(groups, id, targetId, mode);
          if (changes.length > 0) onReorderProjects?.(changes);
        },
      }
    : undefined;

  return (
    <div className="space-y-3">
      {groups.map((group, index) => (
        <ProjectGroupSection
          key={group.key}
          group={group}
          depth={0}
          isFirst={index === 0}
          alternate={index % 2 === 1}
          sidebar={props}
          dnd={dnd}
          workspaceDrag={props.onMoveWorkspace && !props.readOnly ? workspaceDrag : undefined}
        />
      ))}
    </div>
  );
}
