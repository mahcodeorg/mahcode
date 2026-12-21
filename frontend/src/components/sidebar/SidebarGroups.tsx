import { ChevronDown, ChevronRight, MoreHorizontal, Plus } from 'lucide-react';
import type { ProjectRecord, SessionRecord } from '../../api/types';
import type { WorkspaceRecord } from '../../api/workspaces';
import type { SidebarGroup } from '../../sidebar/workspaceTreeModel';
import type { ClickModifiers } from './SessionMiniRow';
import type { MenuPoint } from './sidebarActions';
import { WorkspaceCard } from './WorkspaceCard';

export interface SidebarGroupsProps {
  groups: readonly SidebarGroup[];
  collapsed: ReadonlySet<string>;
  showModels: boolean;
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
  onOpenInSplit?: (sessionId: string) => void;
  /** Another host's tree: no "new workspace" affordance. */
  readOnly?: boolean;
}

const HOVER_BTN =
  'flex h-5 w-5 shrink-0 items-center justify-center rounded text-muted opacity-0 transition-opacity group-hover/header:opacity-100 hover:text-fg focus:opacity-100 hover:bg-fg/10';

/** Project groups with their workspace cards (one host's tree). */
export function SidebarGroups(props: SidebarGroupsProps) {
  const { groups, collapsed, onNewWorkspace } = props;
  return (
    <div className="space-y-3">
      {groups.map((group) => {
        const isCollapsed = collapsed.has(group.key);
        const projectId = group.project?.id;
        return (
          <section key={group.key} aria-label={group.label} className="space-y-1">
            <div className="group/header flex items-center gap-1 px-1">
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
                  onClick={() => onNewWorkspace?.(projectId)}
                  aria-label={`New workspace in ${group.label}`}
                  title={`New workspace in ${group.label}`}
                  className={HOVER_BTN}
                >
                  <Plus size={12} />
                </button>
              ) : null}
            </div>

            {!isCollapsed ? (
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
            ) : null}
          </section>
        );
      })}
    </div>
  );
}
