import { ChevronRight, GitBranch, MoreHorizontal, Plus } from "lucide-react";
import type { DragEvent } from "react";
import { canNestInto } from "../../sidebar/projectReorder";
import type { SidebarGroup } from "../../sidebar/workspaceTreeModel";
import type { ProjectDropState, SidebarGroupsProps } from "./SidebarGroups";
import { BotSection } from "../bots/BotSection";
import { botsCollapsedKey } from "../bots/botRowModel";
import { AgentStatusMark } from "../workspace/AgentStatusMark";
import { SectionHeading } from "./SectionHeading";
import { expandedKey, inlineWorkspace } from "./sessionListModel";
import { ReorderItem, type DragReorder } from './ReorderItem';
import { WorkspaceCard, WorkspaceGitSummary } from "./WorkspaceCard";

const HOVER_BTN =
  "flex h-5 w-5 shrink-0 items-center justify-center rounded text-muted transition-colors hover:bg-fg/10 hover:text-fg";

/** Drag-and-drop wiring shared by every project header in one tree. */
export interface ProjectDnd {
  dragId: string | null;
  drop: ProjectDropState | null;
  onDragStart: (projectId: string, e: DragEvent) => void;
  onDragEnd: () => void;
  onDragEnter: (
    targetId: string,
    canNest: boolean,
    e: DragEvent<HTMLElement>,
  ) => void;
  onDragOver: (
    targetId: string,
    canNest: boolean,
    e: DragEvent<HTMLElement>,
  ) => void;
  onDragLeave: (targetId: string, e: DragEvent<HTMLElement>) => void;
  onDrop: (
    targetId: string,
    canNest: boolean,
    e: DragEvent<HTMLElement>,
  ) => void;
}

/** One project group: header (draggable), workspace cards, nested sub-project groups. */
export function ProjectGroupSection({
  group,
  depth,
  isFirst = false,
  alternate = false,
  sidebar: props,
  knownBotIds,
  dnd,
  workspaceDrag,
}: {
  group: SidebarGroup;
  depth: number;
  isFirst?: boolean;
  alternate?: boolean;
  sidebar: SidebarGroupsProps;
  knownBotIds?: readonly string[];
  dnd?: ProjectDnd;
  workspaceDrag?: DragReorder;
}) {
  const isTopLevel = depth === 0;
  const isOddTop = isTopLevel && alternate;
  const topSurfaceBg = isOddTop
    ? "bg-[color-mix(in_srgb,rgb(var(--fg))_6%,rgb(var(--shell)))]"
    : "bg-[color-mix(in_srgb,rgb(var(--fg))_2%,rgb(var(--shell)))]";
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

  const canAddSession =
    projectId != null && !props.readOnly && props.onNewSession != null;
  const indent = depth * 12;

  return (
    <section
      aria-label={group.label}
      data-project-id={projectId}
      data-project-stripe={isTopLevel ? (alternate ? "odd" : "even") : undefined}
      onDragEnter={
        draggable ? (e) => dnd.onDragEnter(projectId, false, e) : undefined
      }
      onDragOver={
        draggable ? (e) => dnd.onDragOver(projectId, false, e) : undefined
      }
      onDragLeave={
        draggable ? (e) => dnd.onDragLeave(projectId, e) : undefined
      }
      onDrop={draggable ? (e) => dnd.onDrop(projectId, false, e) : undefined}
      className={[
        "group/section relative",
        isTopLevel
          ? isOddTop
            ? `rounded-xl ${isFirst ? "" : "border-t-2 "}border-fg/[0.16] bg-fg/[0.06] px-2 py-1.5 ring-1 ring-inset ring-fg/[0.09]`
            : `rounded-xl ${isFirst ? "" : "border-t-2 "}border-fg/[0.12] bg-fg/[0.02] px-2 py-1.5 ring-1 ring-inset ring-fg/[0.05]`
          : "pb-3",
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
        onDragEnter={
          draggable ? (e) => dnd.onDragEnter(projectId, canNest, e) : undefined
        }
        onDragOver={
          draggable ? (e) => dnd.onDragOver(projectId, canNest, e) : undefined
        }
        onDragLeave={
          draggable ? (e) => dnd.onDragLeave(projectId, e) : undefined
        }
        onDrop={draggable ? (e) => dnd.onDrop(projectId, canNest, e) : undefined}
        className={[
          "group/header sticky top-0 z-10 flex h-8 items-center gap-1 transition-colors",
          isTopLevel
            ? `pr-1 ${isCollapsed ? "rounded-lg" : "rounded-t-lg"}`
            : "pr-2",
          target === "nest"
            ? `${isTopLevel ? topSurfaceBg : "bg-shell"} ring-1 ring-inset ring-unread`
            : isTopLevel
              ? `${topSurfaceBg} hover:bg-[var(--panel-header)]`
              : "bg-shell hover:bg-[var(--panel-header)]",
        ].join(" ")}
        style={{ paddingLeft: 2 + indent }}
      >
        <button
          type="button"
          aria-expanded={!isCollapsed}
          onClick={() => props.onToggleCollapsed?.(group.key)}
          className="flex h-full min-w-0 flex-1 items-center gap-0.5 text-left transition-colors hover:text-fg focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-accent/60"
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
              className={`min-w-0 max-w-full truncate text-[13px] text-fg ${isProject ? "font-semibold" : "font-medium text-muted"}`}
              title={group.label}
            >
              {group.label}
            </span>
            <span
              className="shrink-0 text-[11px] leading-[16px] tabular-nums text-faint"
              title={`${count} sessions`}
            >
              {count}
            </span>
            {inlineNode?.workspace.git ? (
              <WorkspaceGitSummary
                git={inlineNode.workspace.git}
                className="max-w-full shrink-0 whitespace-nowrap text-[11px] !text-faint"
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
        <span className="absolute inset-y-0 right-2 flex items-center bg-[var(--panel-header)] pl-1 opacity-0 transition-opacity group-hover/header:opacity-100 group-focus-within/header:opacity-100">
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
          <div style={indent ? { marginLeft: indent } : undefined}>
            {isProject && projectId != null ? (
              <BotSection
                nowMs={props.nowMs}
                bots={props.botsByProject?.get(projectId) ?? []}
                sessionsById={props.botSessionsById}
                runningManagedByBot={props.runningManagedByBot}
                activeSessionId={props.activeSessionId}
                compactingSessionIds={props.compactingSessionIds}
                projectLabel={group.label}
                showModels={props.showModels}
                readOnly={props.readOnly}
                botOrder={props.botOrder}
                knownBotIds={knownBotIds}
                onMoveBot={props.onMoveBot}
                collapsed={props.collapsed.has(botsCollapsedKey(projectId))}
                onToggleCollapsed={() =>
                  props.onToggleCollapsed?.(botsCollapsedKey(projectId))
                }
                onSelectBot={props.onSelectBot}
                onCreateBot={
                  props.onCreateBot
                    ? () => props.onCreateBot?.(projectId)
                    : undefined
                }
              />
            ) : null}
            {isProject && (canAddSession || group.workspaces.length > 0) ? (
              <div className="mt-1">
                <SectionHeading
                  label="Sessions"
                  add={
                    canAddSession
                      ? {
                          label: `New session in ${group.label}`,
                          onAdd: () => props.onNewSession?.(projectId!),
                        }
                      : undefined
                  }
                />
              </div>
            ) : null}
            <div className={inlineNode ? "" : "space-y-1.5"}>
              {group.workspaces.map((node) => {
                const moreKey = expandedKey(node.workspace.id);
                return (
                  <ReorderItem key={node.workspace.id} drag={workspaceDrag} id={node.workspace.id}>
                  <WorkspaceCard
                    reorder={workspaceDrag}
                    nowMs={props.nowMs}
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
                  </ReorderItem>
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
              knownBotIds={knownBotIds}
              dnd={dnd}
              workspaceDrag={workspaceDrag}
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
