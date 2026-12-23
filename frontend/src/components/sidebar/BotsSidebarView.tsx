import { Bot, Plus } from 'lucide-react';
import { useMemo, useState } from 'react';
import type { BotView } from '../../api/bots';
import type { ProjectRecord, SessionRecord } from '../../api/types';
import type { HostSection } from '../../sidebar/hostSections';
import { BotRow } from '../bots/BotRow';
import { sortManagedSessions } from '../session/overview/ManagedSessionsModal';
import { BotSessionList } from './BotSessionList';
import { canFoldSessions } from './botSessionRows';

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
  onSelectBot?: (bot: BotView) => void;
  onSelectManagedSession?: (session: SessionRecord) => void;
  onCreateBot?: (projectId: string) => void;
  nowMs?: number;
}

export interface FlattenedBotEntry {
  bot: BotView;
  projectLabel?: string;
  session?: SessionRecord;
  runningManagedCount: number;
}

function botLastActivityMs(bot: BotView, session?: SessionRecord): number {
  const iso = session ? (session.last_message_at ?? session.updated_at) : null;
  if (iso) {
    const parsed = Date.parse(iso);
    if (!Number.isNaN(parsed)) return parsed;
  }
  const raw = bot.updated_at;
  if (!Number.isFinite(raw) || raw <= 0) return 0;
  return raw < 1e12 ? raw * 1000 : raw;
}

/** Lower rank sorts first: attention -> unread -> working/waiting/compacting -> failed -> idle. */
export function botSortRank(
  bot: BotView,
  runningManagedCount: number,
  compactingSessionIds?: ReadonlySet<string>,
): number {
  if (bot.attention) return 0;
  if (bot.unread) return 1;
  const compacting = Boolean(bot.compacting) || (compactingSessionIds?.has(bot.session_id) ?? false);
  if (bot.status === 'running' || runningManagedCount > 0 || compacting) return 2;
  if (bot.status === 'faulted') return 3;
  return 4;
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

/** Flat, priority-sorted list of all bots across visible projects. */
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
  onSelectBot,
  onSelectManagedSession,
  onCreateBot,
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

    collected.sort((a, b) => {
      const rankDiff =
        botSortRank(a.bot, a.runningManagedCount, compactingSessionIds) -
        botSortRank(b.bot, b.runningManagedCount, compactingSessionIds);
      if (rankDiff !== 0) return rankDiff;

      const timeDiff = botLastActivityMs(b.bot, b.session) - botLastActivityMs(a.bot, a.session);
      if (timeDiff !== 0) return timeDiff;

      const nameDiff = a.bot.name.localeCompare(b.bot.name);
      if (nameDiff !== 0) return nameDiff;

      return a.bot.id.localeCompare(b.bot.id);
    });

    return collected;
  }, [
    visibleProjects,
    botsByProject,
    botSessionsById,
    runningManagedByBot,
    compactingSessionIds,
  ]);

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
      {entries.map(({ bot, projectLabel, session, runningManagedCount }) => {
        const managed = sortManagedSessions(managedSessionsByBot?.get(bot.session_id) ?? []);
        const selected = bot.session_id === activeSessionId;
        // The bot in use opens by itself; a choice made by hand wins.
        const expanded =
          manualOpen.get(bot.id) ?? (selected || managed.some((m) => m.id === activeSessionId));
        const listId = `bot-sessions-${bot.id}`;

        return (
          <div key={bot.id} className="flex flex-col">
            <BotRow
              bot={bot}
              session={session}
              projectLabel={projectLabel}
              selected={selected}
              showModel={showModels}
              runningManagedCount={runningManagedCount}
              compactingSessionIds={compactingSessionIds}
              onSelect={onSelectBot}
              nowMs={nowMs}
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
    </div>
  );
}
