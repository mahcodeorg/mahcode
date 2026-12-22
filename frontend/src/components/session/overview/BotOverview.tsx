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
  Trash2,
} from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import type { Automation } from '../../../api/automationTypes';
import type { BotCompactOutcome, BotView, PatchBotRequest } from '../../../api/bots';
import type { ApiClient } from '../../../api/http';
import type { ModelInfo, SessionRecord } from '../../../api/types';
import type { SessionMcp } from '../../../session/useSessionMcp';
import { BotAvatar } from '../../bots/BotAvatar';
import {
  botActivityBorderClass,
  botActivityState,
  botStatusLabel,
  countRunningManagedSessions,
  formatTokenCount,
} from '../../bots/botVisuals';
import { shortModelName } from '../ModelPicker';
import { BotSchedulesCard } from './BotSchedulesCard';
import {
  BotSettingsModal,
  type BotSettingsPatch,
  type BotSettingsTab,
} from './BotSettingsModal';
import {
  MANAGED_SESSIONS_PREVIEW_LIMIT,
  ManagedSessionsModal,
  managedSessionDotClass,
  managedSessionLabel,
  sortManagedSessions,
} from './ManagedSessionsModal';
import { McpSection } from './McpSection';
import type { OverviewData } from './OverviewCard';
import { QuotaSection } from './QuotaSection';

export interface BotOverviewActions {
  onUpdateBot: (botId: string, patch: PatchBotRequest) => Promise<BotView>;
  onCompactBot: (botId: string) => Promise<BotCompactOutcome>;
  onDeleteBot: (botId: string) => Promise<void>;
  onStopSession?: (sessionId: string) => Promise<void> | void;
  onOpenSession?: (sessionId: string) => void;
}

export interface BotOverviewProps {
  api: ApiClient;
  bot: BotView;
  mcp: SessionMcp;
  /** Quota state from `useQuota`; null when polling is disabled. */
  quota?: OverviewData['quota'];
  mode: 'floating' | 'popover';
  managedSessions: readonly SessionRecord[];
  models?: readonly ModelInfo[];
  actions: BotOverviewActions;
  onCollapse?: () => void;
  initialSchedules?: readonly Automation[];
  /** Live compaction state from the parent session stream (WS events). */
  isCompacting?: boolean;
  /** Live compaction state alias from the bot's active session. */
  compacting?: boolean;
  /** Optional initial expanded state for compactor settings. */
  defaultSettingsOpen?: boolean;
}

const headerButton =
  'inline-flex h-6 w-6 items-center justify-center rounded-md text-faint transition-colors hover:bg-fg/[0.07] hover:text-fg focus-visible:bg-fg/[0.07] focus-visible:outline-none';

/**
 * Custom right-hand Overview panel rendered when the active session is a
 * Project Bot. Styled to match `OverviewCard` seamlessly.
 */
export function BotOverview({
  api,
  bot,
  mcp,
  quota,
  mode,
  managedSessions,
  models = [],
  actions,
  onCollapse,
  initialSchedules,
  isCompacting: compactingProp = false,
  compacting: sessionCompacting = false,
  defaultSettingsOpen = false,
}: BotOverviewProps) {
  const floating = mode === 'floating';

  const [localCompacting, setLocalCompacting] = useState(false);
  const [compactMsg, setCompactMsg] = useState<string | null>(null);
  const [allSessionsOpen, setAllSessionsOpen] = useState(false);
  const [defaultUtilityModel, setDefaultUtilityModel] = useState<string | null>(null);

  const [settingsOpen, setSettingsOpen] = useState(defaultSettingsOpen);
  const [settingsTab, setSettingsTab] = useState<BotSettingsTab>('general');
  const [savingSettings, setSavingSettings] = useState(false);
  const [settingsError, setSettingsError] = useState<string | null>(null);

  const [confirmDelete, setConfirmDelete] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const isCompacting = sessionCompacting || compactingProp || localCompacting || Boolean(bot.compacting);
  const runningManagedCount = countRunningManagedSessions(managedSessions);
  const activity = botActivityState(bot, runningManagedCount, isCompacting);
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

  useEffect(() => {
    if (typeof api?.getHandoffModel !== 'function') return;
    let active = true;
    api
      .getHandoffModel()
      .then((res) => {
        if (active) setDefaultUtilityModel(res?.model ?? null);
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [api]);

  const contextTokens = bot.context_tokens ?? 0;
  const threshold = bot.auto_compact_tokens ?? 0;
  const ratio = threshold > 0 ? Math.min(1, contextTokens / threshold) : 0;

  const openBotSettings = (tab: BotSettingsTab) => {
    setSettingsError(null);
    setSettingsTab(tab);
    setSettingsOpen(true);
  };

  const handleCompact = async () => {
    setLocalCompacting(true);
    setError(null);
    setCompactMsg(null);
    try {
      const outcome = await actions.onCompactBot(bot.id);
      if (outcome.noop) {
        setCompactMsg('Nothing older to compact yet.');
      } else {
        setCompactMsg(`Compacted ${outcome.compacted_messages} msgs (kept ${outcome.kept_tail_messages}).`);
      }
    } catch (err) {
      setError((err as Error).message || 'Compaction failed');
    } finally {
      setLocalCompacting(false);
    }
  };

  const saveBotSettings = async (patch: BotSettingsPatch) => {
    setSavingSettings(true);
    setSettingsError(null);
    setError(null);
    try {
      await actions.onUpdateBot(bot.id, patch);
      setCompactMsg('Bot settings saved.');
      setSettingsOpen(false);
    } catch (err) {
      setSettingsError((err as Error).message || 'Could not save bot settings');
    } finally {
      setSavingSettings(false);
    }
  };

  const handleDelete = async () => {
    setDeleting(true);
    setError(null);
    try {
      await actions.onDeleteBot(bot.id);
    } catch (err) {
      setError((err as Error).message || 'Could not delete bot');
      setDeleting(false);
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
            {error}
          </p>
        ) : null}

        {/* Bot Profile */}
        <section aria-label="Bot profile" className="space-y-2.5 px-2.5 pb-2 pt-1">
          <div className="flex items-center gap-2.5">
            <button
              type="button"
              aria-label="Change bot avatar"
              title={isCompacting ? 'Compacting…' : 'Change avatar'}
              data-bot-activity={activity}
              onClick={() => openBotSettings('avatar')}
              className="group relative h-14 w-14 shrink-0 rounded-xl transition-transform hover:ring-2 hover:ring-accent/50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[rgb(var(--accent))]"
            >
              <span
                className={clsx(
                  'flex h-full w-full items-center justify-center rounded-xl',
                  avatarBorderClass,
                )}
              >
                <BotAvatar
                  icon={bot.icon}
                  sizeClass="h-full w-full"
                  compacting={isCompacting}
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

          {/* Context Meter + Compact now */}
          <div className="space-y-1.5 border-t border-border/50 pt-2">
            <div className="flex items-center justify-between gap-2 text-[11px]">
              <span className="whitespace-nowrap text-muted tabular-nums">
                Context: {formatTokenCount(contextTokens)}
                {threshold > 0 ? ` / ${formatTokenCount(threshold)}` : ' (auto off)'}
              </span>
              <button
                type="button"
                disabled={isCompacting || bot.status === 'running'}
                onClick={() => void handleCompact()}
                className="inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded-md border border-border px-2 py-0.5 text-[11px] font-medium text-fg transition-colors hover:bg-fg/[0.05] disabled:opacity-40"
              >
                {isCompacting ? <Loader2 className="h-3 w-3 animate-spin" /> : <Minimize2 className="h-3 w-3" />}
                {isCompacting ? 'Compacting…' : 'Compact now'}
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
            {isCompacting ? (
              <div
                role="status"
                aria-live="polite"
                className="flex items-center gap-1.5 rounded-lg border border-accent/40 bg-accent/10 px-2 py-1 text-[10px] font-medium text-accent"
              >
                <Loader2 className="h-3 w-3 shrink-0 animate-spin" aria-hidden />
                <span>Compacting session… chat is locked.</span>
              </div>
            ) : null}
            {compactMsg ? <p className="text-[11px] text-muted">{compactMsg}</p> : null}
          </div>

          {/* Compaction Summary & Bot Settings */}
          <div className="flex items-center justify-between gap-2 border-t border-border/50 pt-2">
            <button
              type="button"
              onClick={() => openBotSettings('compaction')}
              title="Edit compaction settings"
              className="group min-w-0 flex-1 space-y-0.5 rounded-md px-1 py-0.5 text-left text-[10px] leading-4 text-faint transition-colors hover:bg-fg/[0.05] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[rgb(var(--accent))]"
            >
              <div className="truncate font-medium text-muted group-hover:text-fg">
                {bot.compactor_model
                  ? shortModelName(bot.compactor_model, [...models])
                  : defaultUtilityModel
                    ? `Global utility model (${shortModelName(defaultUtilityModel, [...models])})`
                    : 'Global utility model'}
              </div>
              <div className="truncate tabular-nums group-hover:text-muted">
                {threshold > 0 ? `Auto ${formatTokenCount(threshold)}` : 'Auto off'}
                {bot.auto_compact_on_idle ? ' · 1h idle' : ''}
                {` · Keep ${bot.keep_recent_turns} turns`}
              </div>
            </button>
            <button
              type="button"
              onClick={() => openBotSettings('general')}
              className="inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded-md border border-border px-2 py-1 text-[11px] font-medium text-muted transition-colors hover:bg-fg/5 hover:text-fg"
            >
              <Settings2 className="h-3 w-3" aria-hidden />
              Bot settings
            </button>
          </div>

          {/* Danger delete bot */}
          <div className="border-t border-border/50 pt-2">
            {confirmDelete ? (
              <div className="flex items-center justify-between gap-2 rounded-lg border border-danger/40 bg-danger/10 px-2 py-1.5">
                <span className="text-[11px] text-danger">Delete bot & session?</span>
                <div className="flex gap-1">
                  <button
                    type="button"
                    onClick={() => setConfirmDelete(false)}
                    disabled={deleting}
                    className="rounded px-1.5 py-0.5 text-[11px] text-muted hover:text-fg"
                  >
                    Cancel
                  </button>
                  <button
                    type="button"
                    disabled={deleting}
                    onClick={() => void handleDelete()}
                    className="rounded bg-danger px-1.5 py-0.5 text-[11px] font-medium text-white disabled:opacity-50"
                  >
                    {deleting ? 'Deleting…' : 'Confirm'}
                  </button>
                </div>
              </div>
            ) : (
              <button
                type="button"
                onClick={() => setConfirmDelete(true)}
                className="inline-flex items-center gap-1 text-[11px] text-danger/80 transition-colors hover:text-danger"
              >
                <Trash2 className="h-3 w-3" aria-hidden />
                Delete bot
              </button>
            )}
          </div>
        </section>

        <div className="mx-2.5 my-1 h-px bg-border/60" />

        {/* Schedules (Auto-pings) */}
        <BotSchedulesCard api={api} botId={bot.id} projectId={bot.project_id} initialSchedules={initialSchedules} />

        <div className="mx-2.5 my-1 h-px bg-border/60" />

        {/* Managed Sessions */}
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
                    onClick={() => setAllSessionsOpen(true)}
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

        {/* MCP Servers & Quota */}
        <McpSection
          data={mcp.data}
          loading={mcp.loading}
          checking={mcp.checking}
          error={mcp.error}
          onRetry={mcp.reload}
          onCheck={mcp.refresh}
        />
        {quota && (
          <QuotaSection
            provider={quota.provider ?? 'antigravity'}
            snapshot={quota.snapshot}
            stale={quota.stale}
          />
        )}
      </div>

      <ManagedSessionsModal
        open={allSessionsOpen}
        sessions={managedSessions}
        botName={bot.name}
        onOpenSession={actions.onOpenSession}
        onStopSession={actions.onStopSession}
        onClose={() => setAllSessionsOpen(false)}
      />

      <BotSettingsModal
        open={settingsOpen}
        bot={bot}
        models={models}
        initialTab={settingsTab}
        saving={savingSettings}
        error={settingsError}
        onSave={saveBotSettings}
        onClose={() => {
          setSettingsError(null);
          setSettingsOpen(false);
        }}
      />
    </section>
  );
}
