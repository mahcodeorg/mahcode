import { ChevronRight, GitBranch, MoreHorizontal, Plus } from "lucide-react";
import type { DragEvent } from "react";
import { canNestInto } from "../../sidebar/projectReorder";
import type { SidebarGroup } from "../../sidebar/workspaceTreeModel";
import type { ProjectDropState, SidebarGroupsProps } from "./SidebarGroups";
import { ProjectBotStrip } from "../bots/ProjectBotStrip";
import { AgentStatusMark } from "../workspace/AgentStatusMark";
import { expandedKey, inlineWorkspace } from "./sessionListModel";
import { WorkspaceCard, WorkspaceGitSummary } from "./WorkspaceCard";

const HOVER_BTN =
  "flex h-5 w-5 shrink-0 items-center justify-center rounded text-muted transition-colors hover:bg-fg/10 hover:text-fg";

/** Drag-and-drop wiring shared by every project header in one tree. */
export interface ProjectDnd {
  dragId: string | null;
  drop: ProjectDropState | null;
  onDragStart: (projectId: string, e: DragEvent) => void;
  onDragEnd: () => void;
  onDragOver: (
    targetId: string,
    canNest: boolean,
    e: DragEvent<HTMLElement>,
  ) => void;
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
  const target =
    dnd?.drop && dnd.drop.targetId === projectId ? dnd.drop.mode : null;
  const canNest =
    dnd?.dragId != null &&
    projectId != null &&
    depth === 0 &&
    canNestInto(props.groups, dnd.dragId, projectId);

  const inlineNode = inlineWorkspace(group);
  const isProject = group.project != null;
  const count = group.workspaces.reduce((n, w) => n + w.sessions.length, 0);
  const wsLabel = inlineNode
    ? inlineNode.workspace.display_name || inlineNode.workspace.name
    : "";

  return (
    <section
      aria-label={group.label}
      data-project-id={projectId}
      className={[
        "group/section relative pb-1",
        dnd?.dragId === projectId ? "opacity-50" : "",
      ]
        .filter(Boolean)
        .join(" ")}
    >
      {target === "before" ? <DropLine edge="top" /> : null}
      {target === "after" ? <DropLine edge="bottom" /> : null}
      <div
        draggable={draggable}
        data-drop-mode={target ?? undefined}
        onDragStart={
          draggable ? (e) => dnd.onDragStart(projectId, e) : undefined
        }
        onDragEnd={draggable ? dnd.onDragEnd : undefined}
        onDragOver={
          draggable ? (e) => dnd.onDragOver(projectId, canNest, e) : undefined
        }
        onDrop={draggable ? (e) => dnd.onDrop(projectId, e) : undefined}
        className={`group/header sticky top-0 z-10 flex -mx-2 h-7 items-center gap-1 border-t pr-3 transition-colors group-first/section:border-t-0 ${target === "nest" ? "border-unread bg-shell ring-1 ring-inset ring-unread" : "border-border/60 bg-[var(--panel-header)] hover:bg-[var(--panel-header-hover)]"}`}
        style={{ paddingLeft: 12 + depth * 12 }}
      >
        <button
          type="button"
          aria-expanded={!isCollapsed}
          onClick={() => props.onToggleCollapsed?.(group.key)}
          className="flex h-full min-w-0 flex-1 items-center gap-1.5 text-left transition-colors hover:text-fg focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-accent/60"
        >
          <ChevronRight
            size={12}
            aria-hidden
            data-testid="project-chevron"
            data-open={!isCollapsed}
            className={`project-chevron shrink-0 text-faint ${isCollapsed ? "" : "rotate-90"}`}
          />
          {/* Name first, then the count, then branch+diff: items that do not fit wrap
              onto a clipped second row, so the last ones vanish whole. */}
          <span
            data-testid="project-header-meta"
            className="flex h-5 min-w-0 flex-1 flex-wrap items-center gap-x-2 overflow-hidden"
          >
            <span
              className={`min-w-0 max-w-full truncate text-[12px] text-fg ${isProject ? "font-semibold" : "font-medium text-muted"}`}
              title={group.label}
            >
              {group.label}
            </span>
            <span
              className="shrink-0 text-[11px] leading-[16px] tabular-nums text-muted"
              title={`${count} sessions`}
            >
              {count}
            </span>
            {inlineNode?.workspace.git ? (
              <WorkspaceGitSummary
                git={inlineNode.workspace.git}
                className="max-w-full shrink-0 whitespace-nowrap text-[11px] text-muted"
              />
            ) : null}
          </span>
          {isCollapsed &&
          inlineNode &&
          inlineNode.state !== "idle" &&
          inlineNode.state !== "done" ? (
            <AgentStatusMark state={inlineNode.state} size={11} />
          ) : null}
        </button>
        <span className="absolute inset-y-0 right-1 flex items-center bg-[var(--panel-header-hover)] pl-1 opacity-0 transition-opacity group-hover/header:opacity-100 group-focus-within/header:opacity-100">
          {inlineNode && props.onOpenWorkspaceMenu ? (
            <button
              type="button"
              onClick={(e) => {
                const rect = e.currentTarget.getBoundingClientRect();
                props.onOpenWorkspaceMenu?.(inlineNode.workspace, {
                  x: rect.left,
                  y: rect.bottom + 2,
                });
              }}
              aria-label={`Actions for ${wsLabel}`}
              title="Workspace actions"
              className={HOVER_BTN}
            >
              <GitBranch size={12} />
            </button>
          ) : null}
          {group.project && props.onOpenProjectMenu ? (
            <button
              type="button"
              onClick={(e) => {
                const rect = e.currentTarget.getBoundingClientRect();
                props.onOpenProjectMenu?.(group.project!, {
                  x: rect.left,
                  y: rect.bottom + 2,
                });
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
        </span>
      </div>

      {!isCollapsed ? (
        <>
          {isProject && projectId != null ? (
            <div className="ml-3.5 mt-0.5">
              <ProjectBotStrip
                bots={props.botsByProject?.get(projectId) ?? []}
                runningManagedByBot={props.runningManagedByBot}
                activeSessionId={props.activeSessionId}
                compactingSessionIds={props.compactingSessionIds}
                projectLabel={group.label}
                readOnly={props.readOnly}
                onSelectBot={props.onSelectBot}
                onCreateBot={
                  props.onCreateBot ? () => props.onCreateBot?.(projectId) : undefined
                }
                onNewSession={
                  props.onNewSession ? () => props.onNewSession?.(projectId) : undefined
                }
              />
            </div>
          ) : null}
          <div className={isProject ? "ml-3.5 mt-0.5" : "mt-0.5"}>
            <div className={inlineNode ? "" : "space-y-1.5"}>
              {group.workspaces.map((node) => {
                const moreKey = expandedKey(node.workspace.id);
                return (
                  <WorkspaceCard
                    key={node.workspace.id}
                    workspace={node.workspace}
                    sessions={node.sessions}
                    state={node.state}
                    childWorkspaces={node.children}
                    variant={inlineNode ? "inline" : "section"}
                    expanded={props.collapsed.has(moreKey)}
                    onToggleExpanded={() => props.onToggleCollapsed?.(moreKey)}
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
                );
              })}
            </div>
          </div>
          {group.children?.map((child) => (
            <ProjectGroupSection
              key={child.key}
              group={child}
              depth={depth + 1}
              sidebar={props}
              dnd={dnd}
            />
          ))}
        </>
      ) : null}
    </section>
  );
}

function DropLine({ edge }: { edge: "top" | "bottom" }) {
  return (
    <div
      data-drop-line={edge}
      className={`pointer-events-none absolute inset-x-0 z-10 h-0.5 rounded bg-unread ${edge === "top" ? "-top-1.5" : "-bottom-1.5"}`}
    />
  );
}
