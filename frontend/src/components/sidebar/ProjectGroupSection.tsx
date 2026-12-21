import { ChevronDown, ChevronRight, MoreHorizontal, Plus } from 'lucide-react';
import type { DragEvent } from 'react';
import { canNestInto } from '../../sidebar/projectReorder';
import type { SidebarGroup } from '../../sidebar/workspaceTreeModel';
import type { ProjectDropState, SidebarGroupsProps } from './SidebarGroups';
import { WorkspaceCard } from './WorkspaceCard';

const HOVER_BTN =
  'flex h-5 w-5 shrink-0 items-center justify-center rounded text-muted opacity-0 transition-opacity group-hover/header:opacity-100 hover:text-fg focus:opacity-100 hover:bg-fg/10';

/** Drag-and-drop wiring shared by every project header in one tree. */
export interface ProjectDnd {
  dragId: string | null;
  drop: ProjectDropState | null;
  onDragStart: (projectId: string, e: DragEvent) => void;
  onDragEnd: () => void;
  onDragOver: (targetId: string, canNest: boolean, e: DragEvent<HTMLElement>) => void;
  onDrop: (targetId: string, e: DragEvent) => void;
}

/** One project group: header (draggable), workspace cards, nested sub-project groups. */
export function ProjectGroupSection({
  group,
  depth,
  sidebar: props,
  dnd,
}: {
  group: SidebarGroup;
  depth: number;
  sidebar: SidebarGroupsProps;
  dnd?: ProjectDnd;
}) {
  const isCollapsed = props.collapsed.has(group.key);
  const projectId = group.project?.id;
  const draggable = dnd != null && projectId != null;
  const target = dnd?.drop && dnd.drop.targetId === projectId ? dnd.drop.mode : null;
  const canNest = dnd?.dragId != null && projectId != null && depth === 0 && canNestInto(props.groups, dnd.dragId, projectId);

  return (
    <section
      aria-label={group.label}
      data-project-id={projectId}
      className={`relative space-y-1 ${depth > 0 ? 'ml-3 border-l border-border pl-1' : ''} ${dnd?.dragId === projectId ? 'opacity-50' : ''}`}
    >
      {target === 'before' ? <DropLine edge="top" /> : null}
      {target === 'after' ? <DropLine edge="bottom" /> : null}
      <div
        draggable={draggable}
        data-drop-mode={target ?? undefined}
        onDragStart={draggable ? (e) => dnd.onDragStart(projectId, e) : undefined}
        onDragEnd={draggable ? dnd.onDragEnd : undefined}
        onDragOver={draggable ? (e) => dnd.onDragOver(projectId, canNest, e) : undefined}
        onDrop={draggable ? (e) => dnd.onDrop(projectId, e) : undefined}
        className={`group/header flex items-center gap-1 rounded px-1 ${target === 'nest' ? 'bg-unread/15 ring-1 ring-unread' : ''}`}
      >
        <button
          type="button"
          aria-expanded={!isCollapsed}
          onClick={() => props.onToggleCollapsed?.(group.key)}
          className="flex min-w-0 flex-1 items-center gap-1 rounded px-0.5 py-0.5 text-left text-[11px] font-medium text-muted transition-colors hover:text-fg"
        >
          {isCollapsed ? <ChevronRight size={12} className="shrink-0" /> : <ChevronDown size={12} className="shrink-0" />}
          <span className="min-w-0 flex-1 truncate">{group.label}</span>
          <span className="shrink-0 text-[10px] text-faint">{group.workspaces.length}</span>
        </button>
        {group.project && props.onOpenProjectMenu ? (
          <button
            type="button"
            onClick={(e) => {
              const rect = e.currentTarget.getBoundingClientRect();
              props.onOpenProjectMenu?.(group.project!, { x: rect.left, y: rect.bottom + 2 });
            }}
            aria-label={`${group.label} actions`}
            title={`${group.label} actions`}
            className={HOVER_BTN}
          >
            <MoreHorizontal size={12} />
          </button>
        ) : null}
        {projectId != null && !props.readOnly ? (
          <button
            type="button"
            onClick={() => props.onNewWorkspace?.(projectId)}
            aria-label={`New workspace in ${group.label}`}
            title={`New workspace in ${group.label}`}
            className={HOVER_BTN}
          >
            <Plus size={12} />
          </button>
        ) : null}
      </div>

      {!isCollapsed ? (
        <>
          <div className="space-y-1">
            {group.workspaces.map((node) => (
              <WorkspaceCard
                key={node.workspace.id}
                workspace={node.workspace}
                sessions={node.sessions}
                state={node.state}
                childWorkspaces={node.children}
                selected={node.workspace.id === props.activeWorkspaceId}
                activeWorkspaceId={props.activeWorkspaceId}
                activeSessionId={props.activeSessionId}
                showModels={props.showModels}
                onSelectWorkspace={props.onSelectWorkspace}
                onSelectSession={props.onSelectSession}
                multiSelectedIds={props.multiSelectedIds}
                onOpenSessionMenu={props.onOpenSessionMenu}
                onOpenWorkspaceMenu={props.onOpenWorkspaceMenu}
                onDropSession={props.onDropSession}
                onOpenInSplit={props.onOpenInSplit}
              />
            ))}
          </div>
          {group.children?.map((child) => (
            <ProjectGroupSection key={child.key} group={child} depth={depth + 1} sidebar={props} dnd={dnd} />
          ))}
        </>
      ) : null}
    </section>
  );
}

function DropLine({ edge }: { edge: 'top' | 'bottom' }) {
  return (
    <div
      data-drop-line={edge}
      className={`pointer-events-none absolute inset-x-0 z-10 h-0.5 rounded bg-unread ${edge === 'top' ? '-top-1.5' : '-bottom-1.5'}`}
    />
  );
}
