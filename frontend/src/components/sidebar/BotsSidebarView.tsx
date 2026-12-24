import { clsx } from 'clsx';
import { Bot, Plus } from 'lucide-react';
import { useMemo, useState } from 'react';
import type { BotView } from '../../api/bots';
import type { ProjectRecord, SessionRecord } from '../../api/types';
import type { HostSection } from '../../sidebar/hostSections';
import { BotRow } from '../bots/BotRow';
import { sortManagedSessions } from '../session/overview/ManagedSessionsModal';
import { sortByOrder, stepMove, type OrderMove } from '../../sidebar/order';
import { byCreation } from './botOrder';
import { BotSessionList } from './BotSessionList';
import { canFoldSessions } from './botSessionRows';
import { ReorderDropLine } from './DropLine';
import { ReorderMenu } from './ReorderMenu';
import type { MenuPoint } from './sidebarActions';
import { useDragReorder } from './useDragReorder';

// Bots the user opened or closed by hand. Module-level because the sidebar
// unmounts with the phone drawer and when switching to Workspaces.
const manualOpenByBot = new Map<string, boolean>();

export interface BotsSidebarViewProps {
  projects: readonly ProjectRecord[];
  botsByProject?: ReadonlyMap<string, readonly BotView[]>;
  /** When >= 2 hosts are connected, limits visible projects to matching host sections. */
  hostSections?: readonly HostSection[];
  hostFilter?: readonly string[];
  botSessionsById?: ReadonlyMap<string, SessionRecord>;
  runningManagedByBot?: ReadonlyMap<string, number>;
  managedSessionsByBot?: ReadonlyMap<string, readonly SessionRecord[]>;
  compactingSessionIds?: ReadonlySet<string>;
  activeSessionId?: string | null;
  showModels?: boolean;
  /** Bot ids in the user's order; unlisted bots follow in creation order. */
  botOrder?: readonly string[];
  /** Reorder; `known` is every bot id in creation order. Absent = not reorderable. */
  onMoveBot?: (move: OrderMove, known: string[]) => void;
  onSelectBot?: (bot: BotView) => void;
  onSelectManagedSession?: (session: SessionRecord) => void;
  onCreateBot?: (projectId: string) => void;
  /** The "Personal bots" section: `projects` then holds the bots' own folders. */
  personal?: boolean;
  onCreatePersonalBot?: () => void;
  nowMs?: number;
}

export interface FlattenedBotEntry {
  bot: BotView;
  projectLabel?: string;
  session?: SessionRecord;
  runningManagedCount: number;
}

/** Summary indicator for the inactive `Bots` tab dot. */
export function botsTabIndicator(
  botsByProject?: ReadonlyMap<string, readonly BotView[]>,
  runningManagedByBot?: ReadonlyMap<string, number>,
  compactingSessionIds?: ReadonlySet<string>,
): 'attention' | 'working' | null {
  if (!botsByProject) return null;
  let hasWorking = false;
  for (const list of botsByProject.values()) {
    for (const bot of list) {
      if (bot.attention || bot.unread) return 'attention';
      const runningCount = runningManagedByBot?.get(bot.session_id) ?? 0;
      const compacting =
        Boolean(bot.compacting) || (compactingSessionIds?.has(bot.session_id) ?? false);
      if (bot.status === 'running' || runningCount > 0 || compacting) {
        hasWorking = true;
      }
    }
  }
  return hasWorking ? 'working' : null;
}

const NO_ORDER: readonly string[] = [];

/** Flat, user-ordered list of all bots across visible projects. */
export function BotsSidebarView({
  projects,
  botsByProject,
  hostSections,
  hostFilter,
  botSessionsById,
  runningManagedByBot,
  managedSessionsByBot,
  compactingSessionIds,
  activeSessionId = null,
  showModels = true,
  botOrder = NO_ORDER,
  onMoveBot,
  onSelectBot,
  onSelectManagedSession,
  onCreateBot,
  personal = false,
  onCreatePersonalBot,
  nowMs,
}: BotsSidebarViewProps) {
  const [manualOpen, setManualOpen] = useState<ReadonlyMap<string, boolean>>(
    () => new Map(manualOpenByBot),
  );
  const setBotOpen = (botId: string, open: boolean) => {
    manualOpenByBot.set(botId, open);
    setManualOpen(new Map(manualOpenByBot));
  };
  const visibleProjects = useMemo(
    () =>
      hostSections && hostSections.length > 0
        ? hostSections
            .filter((section) => !hostFilter?.length || hostFilter.includes(section.id))
            .flatMap((section) => section.projects)
        : projects,
    [projects, hostSections, hostFilter],
  );

  const [selectedProjectId, setSelectedProjectId] = useState<string>(
    () => visibleProjects[0]?.id ?? '',
  );
  const activeProjectId = visibleProjects.some((p) => p.id === selectedProjectId)
    ? selectedProjectId
    : (visibleProjects[0]?.id ?? '');

  const entries = useMemo<FlattenedBotEntry[]>(() => {
    if (!botsByProject || botsByProject.size === 0) return [];

    const projectNamesById = new Map<string, string>();
    for (const project of visibleProjects) {
      projectNamesById.set(project.id, project.name);
    }

    const collected: FlattenedBotEntry[] = [];
    for (const [projectId, bots] of botsByProject.entries()) {
      if (!projectNamesById.has(projectId)) continue;
      const projectLabel = projectNamesById.get(projectId);
      for (const bot of bots) {
        collected.push({
          bot,
          projectLabel,
          session: botSessionsById?.get(bot.session_id),
          runningManagedCount: runningManagedByBot?.get(bot.session_id) ?? 0,
        });
      }
    }

    collected.sort((a, b) => byCreation(a.bot, b.bot));
    return sortByOrder(collected, botOrder, (entry) => entry.bot.id);
  }, [visibleProjects, botsByProject, botSessionsById, runningManagedByBot, botOrder]);

  const visibleIds = entries.map((entry) => entry.bot.id);
  const move = (change: OrderMove) => {
    // Every bot, filtered-out ones too, so they keep their places.
    const known = [...(botsByProject?.values() ?? [])].flat().sort(byCreation);
    onMoveBot?.(change, known.map((bot) => bot.id));
  };
  const drag = useDragReorder({ ids: visibleIds, onMove: move });
  const [menu, setMenu] = useState<{ id: string; name: string; at: MenuPoint } | null>(null);
  const step = (id: string, delta: -1 | 1) => {
    const change = stepMove(visibleIds, id, delta);
    if (!change) return undefined;
    return () => {
      setMenu(null);
      move(change);
      // The row moves in the DOM; keep the keyboard on it.
      requestAnimationFrame(() =>
        document.querySelector<HTMLElement>(`[data-bot-menu="${CSS.escape(id)}"]`)?.focus(),
      );
    };
  };

  const heading = personal ? (
    <h2 className="px-2 pb-1 pt-1.5 text-[11px] font-semibold uppercase tracking-wider text-faint">
      Personal bots
    </h2>
  ) : null;

  if (entries.length === 0 && personal) {
    return (
      <div className="flex flex-col items-center gap-3 px-4 py-10 text-center" data-testid="personal-bots-empty">
        <span className="flex h-9 w-9 items-center justify-center rounded-xl bg-fg/[0.06] text-muted">
          <Bot size={16} />
        </span>
        <div className="space-y-0.5">
          <p className="text-[12px] font-medium text-fg/90">No personal bots yet</p>
          <p className="text-[11px] leading-4 text-muted">
            An assistant for one person, with its own folder and permissions.
          </p>
        </div>
        {onCreatePersonalBot ? (
          <button
            type="button"
            onClick={onCreatePersonalBot}
            className="inline-flex h-7 items-center justify-center gap-1 rounded-md bg-accent px-2.5 text-[11px] font-medium text-white transition-opacity hover:opacity-90 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/60"
          >
            <Plus size={12} />
            <span>New personal bot</span>
          </button>
        ) : null}
      </div>
    );
  }

  if (entries.length === 0) {
    const canCreate = onCreateBot != null && visibleProjects.length > 0;
    return (
      <div
        className="flex flex-col items-center justify-center gap-3 px-4 py-10 text-center"
        data-testid="bots-sidebar-empty"
      >
        <span className="flex h-9 w-9 items-center justify-center rounded-xl bg-fg/[0.06] text-muted">
          <Bot size={16} />
        </span>
        <div className="space-y-0.5">
          <p className="text-[12px] font-medium text-fg/90">No bots yet</p>
          <p className="text-[11px] leading-4 text-muted">
            {visibleProjects.length === 0
              ? 'Add a project first to create a bot.'
              : canCreate
                ? 'Create a bot to coordinate work inside a project.'
                : 'Create a bot inside a project to see it here.'}
          </p>
        </div>
        {canCreate ? (
          <div className="flex w-full max-w-[200px] flex-col items-stretch gap-2 pt-0.5">
            {visibleProjects.length > 1 ? (
              <select
                aria-label="Project for new bot"
                data-testid="bots-empty-project-select"
                value={activeProjectId}
                onChange={(e) => setSelectedProjectId(e.target.value)}
                className="h-7 w-full rounded-md border border-border bg-panel px-2 text-[11px] text-fg outline-none focus-visible:ring-2 focus-visible:ring-accent/60"
              >
                {visibleProjects.map((project) => (
                  <option key={project.id} value={project.id}>
                    {project.name}
                  </option>
                ))}
              </select>
            ) : null}
            <button
              type="button"
              data-testid="bots-empty-create-btn"
              onClick={() => {
                if (activeProjectId) onCreateBot(activeProjectId);
              }}
              className="inline-flex h-7 items-center justify-center gap-1 rounded-md bg-accent px-2.5 text-[11px] font-medium text-white transition-opacity hover:opacity-90 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/60"
            >
              <Plus size={12} />
              <span>New bot</span>
            </button>
          </div>
        ) : null}
      </div>
    );
  }

  return (
    <div className="flex flex-col gap-px pt-0.5" data-testid="bots-sidebar-list">
      {heading}
      {entries.map(({ bot, projectLabel, session, runningManagedCount }) => {
        const managed = sortManagedSessions(managedSessionsByBot?.get(bot.session_id) ?? []);
        const selected = bot.session_id === activeSessionId;
        // Only the user opens a list: opening a bot must not move the rows.
        const expanded = manualOpen.get(bot.id) ?? false;
        const listId = `bot-sessions-${bot.id}`;
        const dropPlace = drag.dropPlace(bot.id);

        return (
          <div
            key={bot.id}
            data-testid="bot-item"
            className={clsx('relative flex flex-col', drag.dragId === bot.id && 'opacity-50')}
            {...(onMoveBot ? drag.itemProps(bot.id) : {})}
          >
            {dropPlace ? <ReorderDropLine place={dropPlace} /> : null}
            <BotRow
              bot={bot}
              session={session}
              projectLabel={personal ? undefined : projectLabel}
              selected={selected}
              showModel={showModels}
              runningManagedCount={runningManagedCount}
              compactingSessionIds={compactingSessionIds}
              onSelect={onSelectBot}
              nowMs={nowMs}
              onMenu={onMoveBot ? (at) => setMenu({ id: bot.id, name: bot.name, at }) : undefined}
              sessionsToggle={
                canFoldSessions(managed, activeSessionId, compactingSessionIds)
                  ? {
                      count: managed.length,
                      expanded,
                      controlsId: listId,
                      onToggle: () => setBotOpen(bot.id, !expanded),
                    }
                  : undefined
              }
              hideSessionCount={managed.length > 0}
            />
            <BotSessionList
              id={listId}
              botId={bot.id}
              botName={bot.name}
              sessions={managed}
              expanded={expanded}
              activeSessionId={activeSessionId}
              compactingSessionIds={compactingSessionIds}
              onSelect={onSelectManagedSession}
              nowMs={nowMs}
            />
          </div>
        );
      })}
      {menu ? (
        <ReorderMenu
          at={menu.at}
          label={`Actions for ${menu.name}`}
          onClose={() => setMenu(null)}
          onUp={step(menu.id, -1)}
          onDown={step(menu.id, 1)}
        />
      ) : null}
    </div>
  );
}
