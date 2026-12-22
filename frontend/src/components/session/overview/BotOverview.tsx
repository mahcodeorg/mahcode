import { clsx } from 'clsx';
import {
  ChevronDown,
  Loader2,
  MessageSquare,
  Minimize2,
  RefreshCw,
  Square,
  Trash2,
} from 'lucide-react';
import { useState } from 'react';
import type { Automation } from '../../../api/automationTypes';
import type { BotCompactOutcome, BotView, PatchBotRequest } from '../../../api/bots';
import type { ApiClient } from '../../../api/http';
import type { ModelInfo, SessionRecord } from '../../../api/types';
import type { SessionMcp } from '../../../session/useSessionMcp';
import { BotAvatar } from '../../bots/BotAvatar';
import { BotAvatarPickerModal } from '../../bots/BotAvatarPickerModal';
import {
  botActivityBorderClass,
  botActivityState,
  botStatusLabel,
  countRunningManagedSessions,
  formatTokenCount,
} from '../../bots/botVisuals';
import { BotSchedulesCard } from './BotSchedulesCard';
import { McpSection } from './McpSection';
import { ModelPicker } from '../ModelPicker';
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
  /** Optional initial expanded state for compactor settings. */
  defaultSettingsOpen?: boolean;
}

const INPUT_CLASS =
  'w-full rounded-lg border border-input-border bg-surface px-2 py-1 text-[12px] text-fg placeholder:text-faint focus:border-accent/70 focus:outline-none';

/**
 * Custom right-hand Overview panel rendered when the active session is a
 * Project Bot.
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
  defaultSettingsOpen = false,
}: BotOverviewProps) {
  const floating = mode === 'floating';

  const [avatarPickerOpen, setAvatarPickerOpen] = useState(false);
  const [savingAvatar, setSavingAvatar] = useState(false);
  const [instructions, setInstructions] = useState(bot.instructions);
  const [savingCharter, setSavingCharter] = useState(false);
  const [charterMsg, setCharterMsg] = useState<string | null>(null);

  const [compacting, setCompacting] = useState(false);
  const [compactMsg, setCompactMsg] = useState<string | null>(null);
  const isCompacting = compacting || compactingProp;

  const [settingsOpen, setSettingsOpen] = useState(defaultSettingsOpen);
  const [compactorModel, setCompactorModel] = useState(bot.compactor_model ?? '');
  const [autoCompactTokens, setAutoCompactTokens] = useState(
    bot.auto_compact_tokens != null ? String(bot.auto_compact_tokens) : '0',
  );
  const [keepRecentTurns, setKeepRecentTurns] = useState(String(bot.keep_recent_turns));
  const [compactorPrompt, setCompactorPrompt] = useState(bot.compactor_prompt ?? '');
  const [savingCompactor, setSavingCompactor] = useState(false);

  const [confirmDelete, setConfirmDelete] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const contextTokens = bot.context_tokens ?? 0;
  const threshold = bot.auto_compact_tokens ?? 0;
  const ratio = threshold > 0 ? Math.min(1, contextTokens / threshold) : 0;
  const runningManagedCount = countRunningManagedSessions(managedSessions);
  const activity = botActivityState(bot, runningManagedCount);
  const avatarBorderClass = botActivityBorderClass(activity);

  const handleAvatarChange = async (icon: string) => {
    setSavingAvatar(true);
    setError(null);
    try {
      await actions.onUpdateBot(bot.id, { icon });
      setAvatarPickerOpen(false);
    } catch (err) {
      setError((err as Error).message || 'Could not update avatar');
    } finally {
      setSavingAvatar(false);
    }
  };

  const saveCharter = async () => {
    setSavingCharter(true);
    setError(null);
    setCharterMsg(null);
    try {
      await actions.onUpdateBot(bot.id, { instructions });
      setCharterMsg('Saved');
    } catch (err) {
      setError((err as Error).message || 'Could not save instructions');
    } finally {
      setSavingCharter(false);
    }
  };

  const handleCompact = async () => {
    setCompacting(true);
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
      setCompacting(false);
    }
  };

  const saveCompactorSettings = async () => {
    setSavingCompactor(true);
    setError(null);
    try {
      const thresholdNum = Number.parseInt(autoCompactTokens, 10);
      const turnsNum = Number.parseInt(keepRecentTurns, 10);
      await actions.onUpdateBot(bot.id, {
        compactor_model: compactorModel.trim() || null,
        compactor_prompt: compactorPrompt.trim() || null,
        auto_compact_tokens: Number.isFinite(thresholdNum) && thresholdNum > 0 ? thresholdNum : null,
        keep_recent_turns: Number.isFinite(turnsNum) ? Math.min(20, Math.max(1, turnsNum)) : bot.keep_recent_turns,
      });
      setCompactMsg('Compactor settings saved.');
    } catch (err) {
      setError((err as Error).message || 'Could not save compactor settings');
    } finally {
      setSavingCompactor(false);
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
      className={clsx(
        'flex min-h-0 flex-col text-[12px] leading-5',
        floating && 'max-h-full rounded-xl border border-border/60 bg-[rgb(var(--panel))] shadow-xl shadow-black/10 dark:shadow-black/50',
      )}
    >
      <header className="flex h-9 shrink-0 items-center gap-1.5 pl-3.5 pr-2 pt-0.5">
        <h2 className="flex-1 text-[11px] font-semibold uppercase tracking-wider text-faint">Bot Overview</h2>
        <button
          type="button"
          onClick={mcp.refresh}
          aria-label="Refresh bot overview"
          title="Refresh"
          className="inline-flex h-6 w-6 items-center justify-center rounded-md text-faint transition-colors hover:bg-fg/[0.07] hover:text-fg"
        >
          <RefreshCw className="h-3.5 w-3.5" />
        </button>
        {floating && onCollapse ? (
          <button
            type="button"
            onClick={onCollapse}
            aria-label="Collapse overview"
            title="Collapse"
            className="inline-flex h-6 w-6 items-center justify-center rounded-md text-faint transition-colors hover:bg-fg/[0.07] hover:text-fg"
          >
            <ChevronDown className="h-4 w-4 rotate-180" />
          </button>
        ) : null}
      </header>

      <div className="scroll-thin min-h-0 flex-1 space-y-2.5 overflow-y-auto p-2.5 pt-1">
        {error ? (
          <p role="alert" className="rounded-lg border border-danger/40 bg-danger/10 px-2.5 py-1.5 text-[11px] text-danger">
            {error}
          </p>
        ) : null}

        {/* Bot Profile & Charter Card */}
        <section
          aria-label="Bot profile and charter"
          className="space-y-2.5 rounded-xl border border-border/60 bg-[rgb(var(--canvas))]/60 p-2.5"
        >
          <div className="flex items-center gap-2.5">
            <button
              type="button"
              disabled={savingAvatar}
              aria-expanded={avatarPickerOpen}
              aria-label="Change bot avatar"
              title="Change avatar"
              data-bot-activity={activity}
              onClick={() => setAvatarPickerOpen((v) => !v)}
              className="group relative h-14 w-14 shrink-0 rounded-xl focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[rgb(var(--accent))] disabled:opacity-60"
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
                  className={clsx(avatarBorderClass && 'border-transparent')}
                />
              </span>
              <span className="pointer-events-none absolute inset-x-0 bottom-0 z-10 rounded-b-xl bg-black/60 py-0.5 text-center text-[9px] font-medium text-white opacity-0 transition-opacity group-hover:opacity-100 group-focus-visible:opacity-100">
                Change
              </span>
            </button>
            <div className="min-w-0 flex-1">
              <div className="truncate text-[13px] font-semibold text-fg">{bot.name}</div>
              <div className="truncate text-[10px] text-faint">
                {botStatusLabel(bot, runningManagedCount)}
                {bot.selected_model ? ` · ${bot.selected_model}` : ''}
              </div>
            </div>
          </div>

          <div>
            <label htmlFor="bot-charter-input" className="mb-1 block text-[10px] font-semibold uppercase tracking-wider text-faint">
              Charter / Instructions
            </label>
            <textarea
              id="bot-charter-input"
              rows={3}
              value={instructions}
              onChange={(e) => {
                setInstructions(e.target.value);
                setCharterMsg(null);
              }}
              placeholder="Define this bot's purpose and operating rules..."
              className={`${INPUT_CLASS} resize-y`}
            />
            <div className="mt-1 flex items-center justify-between gap-2">
              <span className="text-[10px] text-success">{charterMsg ?? ''}</span>
              <button
                type="button"
                disabled={savingCharter || instructions === bot.instructions}
                onClick={() => void saveCharter()}
                className="inline-flex items-center gap-1 rounded-md bg-accent px-2 py-0.5 text-[11px] font-medium text-accent-fg disabled:opacity-40"
              >
                {savingCharter ? <Loader2 className="h-3 w-3 animate-spin" /> : null}
                Save
              </button>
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
                className="inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded-md border border-border px-2 py-0.5 text-[11px] font-medium text-fg transition-colors hover:bg-fg/5 disabled:opacity-40"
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
            {compactMsg ? <p className="text-[10px] text-muted">{compactMsg}</p> : null}
          </div>

          {/* Collapsible Compactor Settings */}
          <div className="border-t border-border/50 pt-1.5">
            <button
              type="button"
              aria-expanded={settingsOpen}
              onClick={() => setSettingsOpen((v) => !v)}
              className="flex w-full items-center justify-between text-[11px] font-medium text-muted hover:text-fg"
            >
              <span>Compactor settings</span>
              <ChevronDown className={clsx('h-3.5 w-3.5 transition-transform', settingsOpen && 'rotate-180')} />
            </button>
            {settingsOpen ? (
              <div className="mt-2 space-y-2">
                <div>
                  <span className="mb-0.5 block text-[10px] text-faint">Compactor model</span>
                  <div className="flex items-center gap-1.5 rounded-lg border border-input-border bg-surface px-1 py-0.5">
                    <ModelPicker
                      models={models as ModelInfo[]}
                      value={compactorModel.trim() || null}
                      onChange={(id) => setCompactorModel(id)}
                      nativeOnly
                      placement="down"
                      disabled={savingCompactor}
                      className="min-w-0 flex-1"
                    />
                    {compactorModel.trim() ? (
                      <button
                        type="button"
                        disabled={savingCompactor}
                        onClick={() => setCompactorModel('')}
                        className="shrink-0 rounded px-1.5 py-0.5 text-[10px] text-muted hover:bg-fg/10 hover:text-fg disabled:opacity-40"
                      >
                        Clear
                      </button>
                    ) : null}
                  </div>
                  {!compactorModel.trim() ? (
                    <p className="mt-0.5 text-[10px] text-faint">Using default handoff model (native models only).</p>
                  ) : null}
                </div>
                <div className="grid grid-cols-2 gap-2">
                  <div>
                    <label htmlFor="bot-auto-compact" className="mb-0.5 block text-[10px] text-faint">
                      Auto threshold
                    </label>
                    <input
                      id="bot-auto-compact"
                      type="number"
                      min={0}
                      step={10000}
                      value={autoCompactTokens}
                      onChange={(e) => setAutoCompactTokens(e.target.value)}
                      className={`${INPUT_CLASS} tabular-nums`}
                    />
                  </div>
                  <div>
                    <label htmlFor="bot-keep-turns" className="mb-0.5 block text-[10px] text-faint">
                      Keep turns
                    </label>
                    <input
                      id="bot-keep-turns"
                      type="number"
                      min={1}
                      max={20}
                      value={keepRecentTurns}
                      onChange={(e) => setKeepRecentTurns(e.target.value)}
                      className={`${INPUT_CLASS} tabular-nums`}
                    />
                  </div>
                </div>
                <div>
                  <label htmlFor="bot-compactor-prompt" className="mb-0.5 block text-[10px] text-faint">
                    Compactor prompt
                  </label>
                  <textarea
                    id="bot-compactor-prompt"
                    rows={3}
                    value={compactorPrompt}
                    onChange={(e) => setCompactorPrompt(e.target.value)}
                    placeholder="Optional override for the compaction prompt..."
                    className={`${INPUT_CLASS} resize-y`}
                  />
                </div>
                <div className="flex justify-end">
                  <button
                    type="button"
                    disabled={savingCompactor}
                    onClick={() => void saveCompactorSettings()}
                    className="inline-flex items-center gap-1 rounded-md bg-accent px-2 py-0.5 text-[11px] font-medium text-accent-fg disabled:opacity-40"
                  >
                    {savingCompactor ? <Loader2 className="h-3 w-3 animate-spin" /> : null}
                    Save settings
                  </button>
                </div>
              </div>
            ) : null}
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
                    className="rounded px-1.5 py-0.5 text-[10px] text-muted hover:text-fg"
                  >
                    Cancel
                  </button>
                  <button
                    type="button"
                    disabled={deleting}
                    onClick={() => void handleDelete()}
                    className="rounded bg-danger px-1.5 py-0.5 text-[10px] font-medium text-white disabled:opacity-50"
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

        {/* Schedules (Auto-pings) Card */}
        <BotSchedulesCard api={api} botId={bot.id} projectId={bot.project_id} initialSchedules={initialSchedules} />

        {/* Managed Sessions Card */}
        <section
          aria-label="Managed sessions"
          className="rounded-xl border border-border/60 bg-[rgb(var(--canvas))]/60 p-2.5"
        >
          <div className="mb-1.5 flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-faint">
            <MessageSquare className="h-3.5 w-3.5" aria-hidden />
            <span>Managed Sessions</span>
            <span className="rounded-full bg-fg/10 px-1.5 text-[10px] font-medium leading-[16px] text-muted tabular-nums">
              {managedSessions.length}
            </span>
          </div>
          {managedSessions.length === 0 ? (
            <p className="py-1 text-[11px] text-faint">No worker sessions yet.</p>
          ) : (
            <ul className="space-y-1" aria-label="Managed session list">
              {managedSessions.map((session) => {
                const running = session.status === 'running';
                const label = session.title?.trim() || session.agent || 'Untitled session';
                return (
                  <li
                    key={session.id}
                    className="flex items-center gap-1.5 rounded-lg border border-border/40 bg-[rgb(var(--panel))] px-2 py-1"
                  >
                    <span
                      className={clsx(
                        'h-2 w-2 shrink-0 rounded-full',
                        session.attention
                          ? 'bg-warn'
                          : running
                            ? 'bg-accent pulse-dot'
                            : session.status === 'faulted'
                              ? 'bg-danger'
                              : 'bg-success/80',
                      )}
                      aria-hidden
                    />
                    <button
                      type="button"
                      onClick={() => actions.onOpenSession?.(session.id)}
                      className="min-w-0 flex-1 truncate text-left text-[11px] font-medium text-fg hover:text-accent"
                    >
                      {label}
                    </button>
                    {session.attention ? (
                      <span className="shrink-0 rounded bg-warn/15 px-1 text-[10px] font-medium text-warn">
                        {session.attention}
                      </span>
                    ) : (
                      <span className="shrink-0 text-[10px] text-faint">{session.status}</span>
                    )}
                    {running && actions.onStopSession ? (
                      <button
                        type="button"
                        title="Stop session"
                        aria-label={`Stop ${label}`}
                        onClick={() => void actions.onStopSession?.(session.id)}
                        className="inline-flex h-5 w-5 shrink-0 items-center justify-center rounded text-faint hover:bg-danger/10 hover:text-danger"
                      >
                        <Square className="h-2.5 w-2.5 fill-current" />
                      </button>
                    ) : null}
                  </li>
                );
              })}
            </ul>
          )}
        </section>

        {/* MCP & Quota Card */}
        <div className="rounded-xl border border-border/60 bg-[rgb(var(--canvas))]/60 px-1 py-1">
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
      </div>

      <BotAvatarPickerModal
        open={avatarPickerOpen}
        value={bot.icon}
        saving={savingAvatar}
        onSelect={(next) => void handleAvatarChange(next)}
        onClose={() => setAvatarPickerOpen(false)}
      />
    </section>
  );
}
