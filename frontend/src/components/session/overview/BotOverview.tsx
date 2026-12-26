import { clsx } from 'clsx';
import {
  ChevronDown,
  Loader2,
  MessageSquare,
  Minimize2,
  Pencil,
  RefreshCw,
  Settings2,
  Square,
} from 'lucide-react';
import { useMemo, useState } from 'react';
import type { Automation } from '../../../api/automationTypes';
import type { BotCompactOutcome, BotView, PatchBotRequest } from '../../../api/bots';
import type { ApiClient } from '../../../api/http';
import type { ModelInfo, SessionRecord } from '../../../api/types';
import type { MahcodeSocket } from '../../../api/ws';
import type { SessionMcp } from '../../../session/useSessionMcp';
import { isPersonalBot } from '../../../api/bots';
import { useBotAccess } from '../../../hooks/useBotAccess';
import { AccessCards } from '../../bots/access/AccessCards';
import { BotAvatar } from '../../bots/BotAvatar';
import {
  botActivityBorderClass,
  botActivityState,
  botAvatarMood,
  botStatusLabel,
  countRunningManagedSessions,
  formatTokenCount,
  compactingLabel,
} from '../../bots/botVisuals';
import { shortModelName } from '../ModelPicker';
import type { BotContextHandle } from '../../../session/useBotContext';
import { BotContextRow } from './context/BotContextRow';
import { BotContextUpdateCard } from './context/BotContextUpdateCard';
import { CompactionCard, type CompactionView } from './CompactionCard';
import { BotSchedulesCard, type BotSchedulesCardProps } from './BotSchedulesCard';
import type { BotSettingsTab } from './BotSettingsModal';
import {
  MANAGED_SESSIONS_PREVIEW_LIMIT,
  managedSessionDotClass,
  managedSessionLabel,
  sortManagedSessions,
} from './ManagedSessionsModal';
import { MailboxRow } from './MailboxRow';
import { McpSection } from './McpSection';
import { PersonalBotRows } from './PersonalBotRows';
import type { OverviewData } from './OverviewCard';
import { QuotaSection } from './QuotaSection';
import { ErrorText } from '../../ui/ErrorText';
import { SECTION_LABEL } from '../../../api/utilityModels';
import { useUtilityModels } from '../../../hooks/useUtilityModels';
import { sectionModelName } from '../../utility/UtilityModelField';

export interface BotOverviewActions {
  onUpdateBot: (botId: string, patch: PatchBotRequest) => Promise<BotView>;
  onCompactBot: (botId: string) => Promise<BotCompactOutcome>;
  onDeleteBot: (botId: string, deleteFolder?: boolean) => Promise<void>;
  onStopSession?: (sessionId: string) => Promise<void> | void;
  onOpenSession?: (sessionId: string) => void;
}

export interface BotOverviewProps {
  api: ApiClient;
  /** Keeps the Agent mailbox row current. */
  socket?: MahcodeSocket;
  bot: BotView;
  mcp: SessionMcp;
  /** Quota state from `useQuota`; null when polling is disabled. */
  quota?: OverviewData['quota'];
  mode: 'floating' | 'popover';
  managedSessions: readonly SessionRecord[];
  models?: readonly ModelInfo[];
  actions: BotOverviewActions;
  /** Dialogs are owned by the host so they outlive the overview popover. */
  onOpenSettings?: (tab: BotSettingsTab) => void;
  onShowAllSessions?: () => void;
  onOpenSchedule?: BotSchedulesCardProps['onOpenSchedule'];
  /** Set by the host; the row shows only while the bot keeps a context. */
  botContext?: BotContextHandle;
  onOpenContext?: () => void;
  onOpenCompaction?: () => void;
  onCollapse?: () => void;
  initialSchedules?: readonly Automation[];
  /** Increment to refresh the schedule count badge. */
  schedulesRefreshKey?: number;
  /** Live compaction state from the parent session stream (WS events). */
  isCompacting?: boolean;
  /** Live compaction state alias from the bot's active session. */
  compacting?: boolean;
  /** Stage and start of the running compaction, from the session stream. */
  compaction?: CompactionView | null;
}

const headerButton =
  'inline-flex h-6 w-6 items-center justify-center rounded-md text-faint transition-colors hover:bg-fg/[0.07] hover:text-fg focus-visible:bg-fg/[0.07] focus-visible:outline-none';

/**
 * Custom right-hand Overview panel rendered when the active session is a
 * Project Bot. Styled to match `OverviewCard` seamlessly.
 */
export function BotOverview({
  api,
  socket,
  bot,
  mcp,
  quota,
  mode,
  managedSessions,
  models = [],
  actions,
  onOpenSettings,
  onShowAllSessions,
  onOpenSchedule,
  botContext,
  onOpenContext,
  onOpenCompaction,
  onCollapse,
  initialSchedules,
  schedulesRefreshKey,
  isCompacting: compactingProp = false,
  compacting: sessionCompacting = false,
  compaction = null,
}: BotOverviewProps) {
  const floating = mode === 'floating';
  const personal = isPersonalBot(bot);
  const access = useBotAccess(api, personal ? bot.id : undefined, socket, bot.private);

  const [localCompacting, setLocalCompacting] = useState(false);
  const [compactMsg, setCompactMsg] = useState<string | null>(null);
  const utility = useUtilityModels(api);
  const utilitySection = bot.utility ?? 'general';

  const [error, setError] = useState<string | null>(null);

  const isCompacting = sessionCompacting || compactingProp || localCompacting || Boolean(bot.compacting || bot.summarizing);
  const runningManagedCount = countRunningManagedSessions(managedSessions);
  const activity = botActivityState(bot, runningManagedCount, isCompacting);
  const mood = botAvatarMood(bot, runningManagedCount, isCompacting);
  const statusText = botStatusLabel(bot, runningManagedCount, isCompacting);
  const avatarBorderClass = isCompacting ? null : botActivityBorderClass(activity);

  const sortedSessions = useMemo(() => sortManagedSessions(managedSessions), [managedSessions]);
  const previewSessions = useMemo(
    () => sortedSessions.slice(0, MANAGED_SESSIONS_PREVIEW_LIMIT),
    [sortedSessions],
  );
  const hasMoreSessions = sortedSessions.length > MANAGED_SESSIONS_PREVIEW_LIMIT;
  const runningCount = useMemo(
    () => sortedSessions.filter((s) => s.status === 'running').length,
    [sortedSessions],
  );


  const contextTokens = bot.context_tokens ?? 0;
  const threshold = bot.auto_compact_tokens ?? 0;
  const ratio = threshold > 0 ? Math.min(1, contextTokens / threshold) : 0;

  const handleCompact = async () => {
    setLocalCompacting(true);
    setError(null);
    setCompactMsg(null);
    try {
      const outcome = await actions.onCompactBot(bot.id);
      if (outcome.noop) {
        setCompactMsg('Nothing to compact yet. Recent messages are kept as they are.');
      } else {
        setCompactMsg(`Compacted ${outcome.compacted_messages} msgs (kept ${outcome.kept_tail_messages}).`);
      }
    } catch (err) {
      setError((err as Error).message || 'Compaction failed');
    } finally {
      setLocalCompacting(false);
    }
  };

  return (
    <section
      aria-label="Bot overview"
      data-bot-state={activity}
      className={clsx(
        'flex min-h-0 flex-col text-[13px] leading-5',
        floating && 'max-h-full rounded-xl border border-border/60 bg-shell shadow-xl shadow-black/10 dark:shadow-black/50',
      )}
    >
      <header className="flex h-9 shrink-0 items-center gap-1 pl-3.5 pr-2 pt-0.5">
        <h2 className="flex-1 text-[11px] font-semibold uppercase tracking-wider text-faint">Bot Overview</h2>
        {floating && onCollapse ? (
          <button
            type="button"
            onClick={onCollapse}
            aria-label="Collapse overview"
            title="Collapse"
            className={headerButton}
          >
            <ChevronDown className="h-4 w-4 rotate-180" />
          </button>
        ) : null}
        <button
          type="button"
          onClick={mcp.refresh}
          aria-label="Refresh bot overview"
          title="Refresh"
          className={headerButton}
        >
          <RefreshCw className="h-3.5 w-3.5" />
        </button>
      </header>

      <div className="scroll-thin min-h-0 flex-1 overflow-y-auto px-1 pb-1">
        {error ? (
          <p role="alert" className="mx-1.5 mb-2 rounded-lg border border-danger/40 bg-danger/10 px-2.5 py-1.5 text-[11px] text-danger">
            <ErrorText text={error} />
          </p>
        ) : null}

        {/* Bot Profile */}
        <section aria-label="Bot profile" className="space-y-2.5 px-2.5 pb-2 pt-1">
          <div className="flex items-center gap-2.5">
            <button
              type="button"
              aria-label="Change bot avatar"
              title={isCompacting ? compactingLabel(bot) : 'Change avatar'}
              data-bot-activity={activity}
              onClick={() => onOpenSettings?.('avatar')}
              className="bot-avatar-host group relative h-24 w-24 shrink-0 rounded-2xl transition-transform hover:ring-2 hover:ring-accent/50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[rgb(var(--accent))]"
            >
              <span
                className={clsx(
                  'flex h-full w-full items-center justify-center rounded-2xl',
                  avatarBorderClass,
                )}
              >
                <BotAvatar
                  icon={bot.icon}
                  sizeClass="h-full w-full"
                  roundedClass="rounded-2xl"
                  compacting={isCompacting}
                  compactingLabel={compactingLabel(bot)}
                  mood={mood}
                  className={clsx(avatarBorderClass && 'border-transparent')}
                />
              </span>
              <span
                aria-hidden
                className="pointer-events-none absolute -right-1 -bottom-1 z-10 flex h-5 w-5 items-center justify-center rounded-full border border-border bg-panel text-muted opacity-0 shadow-sm transition-opacity group-hover:opacity-100 group-focus-visible:opacity-100"
              >
                <Pencil className="h-2.5 w-2.5" />
              </span>
            </button>
            <div className="min-w-0 flex-1">
              <div className="truncate text-[13px] font-semibold text-fg">{bot.name}</div>
              {bot.description ? (
                <p className="line-clamp-2 break-words text-[11px] leading-snug text-muted">
                  {bot.description}
                </p>
              ) : null}
              <div
                className={clsx(
                  'truncate text-[11px]',
                  isCompacting ? 'font-medium text-accent' : 'text-faint',
                )}
              >
                {statusText}
                {bot.selected_model ? ` · ${bot.selected_model}` : ''}
              </div>
            </div>
          </div>

          {personal ? <AccessCards bot={bot} state={access} className="space-y-2" /> : null}

          {bot.context_enabled && !bot.private && botContext ? (
            <BotContextUpdateCard context={botContext} onOpen={onOpenContext} />
          ) : null}
          <CompactionCard
            compaction={isCompacting && !bot.summarizing ? (compaction ?? { since: null, progress: null }) : null}
            onOpen={onOpenCompaction}
          />

          {/* Context Meter + Compact now */}
          <div className="space-y-1.5 border-t border-border/50 pt-2">
            <div className="flex items-center justify-between gap-2 text-[11px]">
              <span className="whitespace-nowrap text-muted tabular-nums">
                Context: {formatTokenCount(contextTokens)}
                {threshold > 0 ? ` / ${formatTokenCount(threshold)}` : ' (auto off)'}
              </span>
              <button
                type="button"
                disabled={!(isCompacting && !bot.summarizing && onOpenCompaction) && (isCompacting || bot.status === 'running')}
                onClick={() => {
                  if (isCompacting && !bot.summarizing && onOpenCompaction) {
                    onOpenCompaction();
                    return;
                  }
                  void handleCompact();
                }}
                aria-label={isCompacting && !bot.summarizing && onOpenCompaction ? 'Inspect live compaction' : undefined}
                title={isCompacting && !bot.summarizing && onOpenCompaction ? 'Inspect live compaction' : undefined}
                className="inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded-md border border-border px-2 py-0.5 text-[11px] font-medium text-fg transition-colors hover:bg-fg/[0.05] disabled:opacity-40"
              >
                {isCompacting ? <Loader2 className="h-3 w-3 animate-spin" /> : <Minimize2 className="h-3 w-3" />}
                {isCompacting ? compactingLabel(bot) : 'Compact now'}
              </button>
            </div>
            {threshold > 0 ? (
              <div className="h-1.5 overflow-hidden rounded-full bg-fg/10">
                <div
                  className={clsx('h-full rounded-full transition-all', ratio >= 0.85 ? 'bg-[rgb(var(--working))]' : 'bg-accent')}
                  style={{ width: `${Math.round(ratio * 100)}%` }}
                />
              </div>
            ) : null}
            {compactMsg ? <p role="status" className="text-[11px] text-muted">{compactMsg}</p> : null}
          </div>

          {/* Compaction Summary & Bot Settings */}
          <div className="flex items-center justify-between gap-2 border-t border-border/50 pt-2">
            <button
              type="button"
              onClick={() => onOpenSettings?.('compaction')}
              title="Edit utility model settings"
              className="group min-w-0 flex-1 space-y-0.5 rounded-md px-1 py-0.5 text-left text-[10px] leading-4 text-faint transition-colors hover:bg-fg/[0.05] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[rgb(var(--accent))]"
            >
              <div className="truncate font-medium text-muted group-hover:text-fg">
                {bot.compactor_model
                  ? shortModelName(bot.compactor_model, [...models])
                  : `${SECTION_LABEL[utilitySection]} utility model (${sectionModelName(utilitySection, utility, models)})`}
              </div>
              <div className="truncate tabular-nums group-hover:text-muted">
                {threshold > 0 ? `Auto ${formatTokenCount(threshold)}` : 'Auto off'}
                {bot.auto_compact_on_idle ? ' · 1h idle' : ''}
                {bot.context_enabled ? ' · Context' : ''}
                {` · Keep ${bot.keep_recent_turns} turns`}
              </div>
            </button>
            <button
              type="button"
              onClick={() => onOpenSettings?.('general')}
              className="inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded-md border border-border px-2 py-1 text-[11px] font-medium text-muted transition-colors hover:bg-fg/5 hover:text-fg"
            >
              <Settings2 className="h-3 w-3" aria-hidden />
              Bot settings
            </button>
          </div>
        </section>

        <div className="mx-2.5 my-1 h-px bg-border/60" />

        {personal ? (
          <>
            <PersonalBotRows
              bot={bot}
              api={api}
              botId={bot.id}
              onOpenPermissions={() => onOpenSettings?.('permissions')}
              onOpenTelegram={() => onOpenSettings?.('telegram')}
            />
            <div className="mx-2.5 my-1 h-px bg-border/60" />
          </>
        ) : null}

        {bot.context_enabled && !bot.private && botContext ? (
          <>
            <BotContextRow context={botContext} onOpen={onOpenContext} />
            <div className="mx-2.5 my-1 h-px bg-border/60" />
          </>
        ) : null}

        {/* Schedules (Auto-pings) */}
        <BotSchedulesCard
          api={api}
          botId={bot.id}
          onOpenSchedules={() => onOpenSettings?.('schedules')}
          onOpenSchedule={onOpenSchedule}
          initialSchedules={initialSchedules}
          refreshKey={schedulesRefreshKey}
        />

        <div className="mx-2.5 my-1 h-px bg-border/60" />

        {personal ? null : (
          <MailboxRow api={api} socket={socket} botId={bot.id} onOpen={() => onOpenSettings?.('mailbox')} />
        )}

        {/* Managed Sessions */}
        {personal && !bot.permissions?.mahcode && sortedSessions.length === 0 ? null : (
        <>
        <section aria-label="Managed sessions" className="px-2 py-1">
          <div className="mb-1 flex items-center gap-2 px-0.5 text-[11px] font-semibold uppercase tracking-wider text-faint">
            <MessageSquare className="h-3.5 w-3.5 text-muted" aria-hidden />
            <span>Managed Sessions</span>
            <span className="rounded-full bg-fg/10 px-1.5 text-[11px] font-medium leading-[18px] text-muted tabular-nums">
              {sortedSessions.length}
            </span>
            {runningCount > 0 ? (
              <span className="text-[11px] font-normal normal-case tracking-normal text-accent">
                {runningCount} running
              </span>
            ) : null}
          </div>
          {sortedSessions.length === 0 ? (
            <p className="px-0.5 py-1 text-[12px] text-faint">No worker sessions yet.</p>
          ) : (
            <ul className="pb-0.5" aria-label="Managed session list">
              {previewSessions.map((session) => {
                const running = session.status === 'running';
                const label = managedSessionLabel(session);
                return (
                  <li
                    key={session.id}
                    className="group flex h-7 touch:h-9 items-center gap-2 rounded-md pl-1 pr-1 transition-colors hover:bg-fg/[0.05]"
                  >
                    <span className="flex w-4 shrink-0 justify-center">
                      <span
                        className={clsx('h-2 w-2 shrink-0 rounded-full', managedSessionDotClass(session))}
                        aria-hidden
                      />
                    </span>
                    <button
                      type="button"
                      onClick={() => actions.onOpenSession?.(session.id)}
                      className={clsx(
                        'min-w-0 flex-1 truncate text-left text-[12px] focus-visible:outline-none',
                        running ? 'shimmer-text font-medium' : session.status === 'faulted' ? 'text-danger' : 'text-fg/90 hover:text-fg',
                      )}
                    >
                      {label}
                    </button>
                    {session.attention ? (
                      <span className="shrink-0 rounded bg-warn/15 px-1 text-[10px] font-medium text-warn">
                        {session.attention}
                      </span>
                    ) : (
                      <span className="shrink-0 text-[11px] text-faint">{session.status}</span>
                    )}
                    {running && actions.onStopSession ? (
                      <button
                        type="button"
                        title="Stop session"
                        aria-label={`Stop ${label}`}
                        onClick={() => void actions.onStopSession?.(session.id)}
                        className="inline-flex h-5 w-5 shrink-0 items-center justify-center rounded text-faint transition-colors hover:bg-danger/10 hover:text-danger"
                      >
                        <Square className="h-2.5 w-2.5 fill-current" />
                      </button>
                    ) : null}
                  </li>
                );
              })}
              {hasMoreSessions ? (
                <li>
                  <button
                    type="button"
                    onClick={onShowAllSessions}
                    className="flex h-7 touch:h-9 w-full items-center rounded-md pl-7 pr-2 text-left text-xs text-muted transition-colors hover:bg-fg/[0.05] hover:text-fg"
                  >
                    Show all ({sortedSessions.length})
                  </button>
                </li>
              ) : null}
            </ul>
          )}
        </section>

        <div className="mx-2.5 my-1 h-px bg-border/60" />
        </>
        )}

        {/* MCP Servers & Quota */}
        {personal && !bot.permissions?.mcp ? null : (
          <McpSection
            data={mcp.data}
            loading={mcp.loading}
            checking={mcp.checking}
            error={mcp.error}
            onRetry={mcp.reload}
            onCheck={mcp.refresh}
          />
        )}
        {quota && (
          <QuotaSection
            provider={quota.provider ?? 'antigravity'}
            snapshot={quota.snapshot}
            stale={quota.stale}
            loading={quota.loading}
            onRefresh={quota.onRefresh}
          />
        )}
      </div>
    </section>
  );
}
