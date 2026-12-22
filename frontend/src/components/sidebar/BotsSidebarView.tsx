import { Bot } from 'lucide-react';
import { useMemo } from 'react';
import type { BotView } from '../../api/bots';
import type { ProjectRecord, SessionRecord } from '../../api/types';
import type { HostSection } from '../../sidebar/hostSections';
import { BotRow } from '../bots/BotRow';

export interface BotsSidebarViewProps {
  projects: readonly ProjectRecord[];
  botsByProject?: ReadonlyMap<string, readonly BotView[]>;
  /** When >= 2 hosts are connected, limits visible projects to matching host sections. */
  hostSections?: readonly HostSection[];
  hostFilter?: readonly string[];
  botSessionsById?: ReadonlyMap<string, SessionRecord>;
  runningManagedByBot?: ReadonlyMap<string, number>;
  compactingSessionIds?: ReadonlySet<string>;
  activeSessionId?: string | null;
  showModels?: boolean;
  onSelectBot?: (bot: BotView) => void;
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
  compactingSessionIds,
  activeSessionId = null,
  showModels = true,
  onSelectBot,
  nowMs,
}: BotsSidebarViewProps) {
  const entries = useMemo<FlattenedBotEntry[]>(() => {
    if (!botsByProject || botsByProject.size === 0) return [];

    const visibleProjects =
      hostSections && hostSections.length > 0
        ? hostSections
            .filter((section) => !hostFilter?.length || hostFilter.includes(section.id))
            .flatMap((section) => section.projects)
        : projects;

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
    projects,
    botsByProject,
    hostSections,
    hostFilter,
    botSessionsById,
    runningManagedByBot,
    compactingSessionIds,
  ]);

  if (entries.length === 0) {
    return (
      <div
        className="flex flex-col items-center justify-center gap-2 px-4 py-10 text-center"
        data-testid="bots-sidebar-empty"
      >
        <span className="flex h-9 w-9 items-center justify-center rounded-xl bg-fg/[0.06] text-muted">
          <Bot size={16} />
        </span>
        <div className="space-y-0.5">
          <p className="text-[12px] font-medium text-fg/90">No bots yet</p>
          <p className="text-[11px] leading-4 text-muted">
            Create a bot inside a project to see it here.
          </p>
        </div>
      </div>
    );
  }

  return (
    <div className="flex flex-col gap-px pt-0.5" data-testid="bots-sidebar-list">
      {entries.map(({ bot, projectLabel, session, runningManagedCount }) => (
        <BotRow
          key={bot.id}
          bot={bot}
          session={session}
          projectLabel={projectLabel}
          selected={bot.session_id === activeSessionId}
          showModel={showModels}
          runningManagedCount={runningManagedCount}
          compactingSessionIds={compactingSessionIds}
          onSelect={onSelectBot}
          nowMs={nowMs}
        />
      ))}
    </div>
  );
}
