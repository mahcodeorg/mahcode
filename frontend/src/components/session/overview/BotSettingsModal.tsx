import { BelongsToField } from '../../bots/BelongsToField';
import { CalendarClock, FileText, Loader2, Mailbox, Palette, Send, ShieldCheck, Trash2 } from 'lucide-react';
import { useEffect, useState, type FormEvent } from 'react';
import type { Automation } from '../../../api/automationTypes';
import { isPersonalBot, type BotPermissions, type BotView, type PatchBotRequest } from '../../../api/bots';
import type { ApiClient } from '../../../api/http';
import type { ModelInfo } from '../../../api/types';
import type { MahcodeSocket } from '../../../api/ws';
import { AutoCompactSlider, snapAutoCompactTokens } from '../../bots/AutoCompactSlider';
import { BotAvatar } from '../../bots/BotAvatar';
import { BotAvatarPicker } from '../../bots/BotAvatarPicker';
import { resolveBotAvatarDisplay } from '../../bots/botVisuals';
import { Notice, SectionHeader, SettingRow, SettingsGroup } from '../../settings/SettingsParts';
import { SettingsShell, type SettingsNavGroup } from '../../settings/SettingsShell';
import { samePermissions } from '../../bots/permissionState';
import { PersonalTelegramPage } from '../../telegram/PersonalTelegramPage';
import { AgentMailboxSection } from './AgentMailboxSection';
import { FolderAccess } from '../../bots/access/FolderAccess';
import { BotPermissionsTab } from './BotPermissionsTab';
import { PrivateChatSetting } from '../private/PrivateChatSetting';
import { DeleteFolderChoice } from './DeleteFolderChoice';
import { BotSchedulesTab } from './BotSchedulesTab';
import { CONTEXT_SETTING_HELP, CONTEXT_SETTING_TITLE } from './context/contextText';
import { useAgentMailbox } from './useAgentMailbox';
import { SETTINGS_NAV } from '../../settings/settingsNav';
import { useUtilityModels } from '../../../hooks/useUtilityModels';
import { UtilityModelField } from '../../utility/UtilityModelField';

export type BotSettingsTab =
  | 'general'
  | 'avatar'
  | 'compaction'
  | 'schedules'
  | 'permissions'
  | 'mailbox'
  | 'telegram';

export type BotSettingsPatch = Pick<
  PatchBotRequest,
  | 'name'
  | 'description'
  | 'belongs_to'
  | 'icon'
  | 'instructions'
  | 'compactor_model'
  | 'utility'
  | 'auto_compact_tokens'
  | 'auto_compact_on_idle'
  | 'context_enabled'
  | 'quota_resume_enabled'
  | 'keep_recent_turns'
  | 'telegram_enabled'
  | 'telegram_important'
  | 'telegram_emoji'
  | 'permissions'
>;

export type BotSettingsBot = Pick<
  BotView,
  | 'name'
  | 'description'
  | 'belongs_to'
  | 'icon'
  | 'instructions'
  | 'compactor_model'
  | 'utility'
  | 'auto_compact_tokens'
  | 'auto_compact_on_idle'
  | 'context_enabled'
  | 'quota_resume_enabled'
  | 'keep_recent_turns'
  | 'telegram_enabled'
  | 'telegram_important'
  | 'telegram_emoji'
  | 'telegram_default_emoji'
  | 'kind'
  | 'permissions'
  | 'folder'
  | 'folder_created'
  | 'private'
  | 'private_notice_pending'
> &
  Partial<Pick<BotView, 'selected_model'>>;

export interface BotSettingsModalProps {
  open: boolean;
  bot: BotSettingsBot;
  models: readonly ModelInfo[];
  api?: ApiClient;
  /** Keeps the Agent mailbox page current. */
  socket?: MahcodeSocket;
  botId?: string;
  projectId?: string;
  initialTab?: BotSettingsTab;
  initialSchedules?: readonly Automation[];
  onSchedulesChanged?: (count: number) => void;
  /** Increment to reload the Schedules tab. */
  schedulesRefreshKey?: number;
  saving?: boolean;
  error?: string | null;
  onSave: (patch: BotSettingsPatch) => void | Promise<void>;
  onDelete?: (deleteFolder?: boolean) => void | Promise<void>;
  onClose: () => void;
}

export interface BotSettingsFormProps {
  bot: BotSettingsBot;
  models: readonly ModelInfo[];
  api?: ApiClient;
  /** Keeps the Agent mailbox page current. */
  socket?: MahcodeSocket;
  botId?: string;
  projectId?: string;
  initialTab?: BotSettingsTab;
  initialSchedules?: readonly Automation[];
  onSchedulesChanged?: (count: number) => void;
  /** Increment to reload the Schedules tab. */
  schedulesRefreshKey?: number;
  saving?: boolean;
  error?: string | null;
  defaultConfirmDelete?: boolean;
  onSave: (patch: BotSettingsPatch) => void | Promise<void>;
  onDelete?: (deleteFolder?: boolean) => void | Promise<void>;
  onClose: () => void;
}

const INPUT_CLASS =
  'w-full rounded-xl bg-fg/[0.045] px-3 py-2 text-[13px] text-fg ring-1 ring-fg/[0.07] transition-colors placeholder:text-faint focus:bg-fg/[0.06] focus:ring-accent/45 focus:outline-none disabled:opacity-50';

/** The same tile as Settings > Utility models. */
const UTILITY_PAGE = SETTINGS_NAV.flatMap((group) => group.sections).find((section) => section.id === 'utility')!;

const BOT_NAV_GROUPS: SettingsNavGroup<BotSettingsTab>[] = [
  {
    items: [
      {
        id: 'general',
        label: 'General',
        icon: FileText,
        iconClass: 'bg-sky-500/15 text-sky-600 ring-sky-500/25 dark:text-sky-300',
      },
      {
        id: 'avatar',
        label: 'Avatar',
        icon: Palette,
        iconClass: 'bg-violet-500/15 text-violet-600 ring-violet-500/25 dark:text-violet-300',
      },
      // The tab id stays `compaction`, so existing openers keep working.
      { id: 'compaction', label: 'Utility model', icon: UTILITY_PAGE.icon, iconClass: UTILITY_PAGE.iconClass },
      {
        id: 'schedules',
        label: 'Schedules',
        icon: CalendarClock,
        iconClass: 'bg-emerald-500/15 text-emerald-600 ring-emerald-500/25 dark:text-emerald-300',
      },
    ],
  },
];

const PERMISSIONS_NAV_ITEM = {
  id: 'permissions' as const,
  label: 'Permissions',
  icon: ShieldCheck,
  iconClass: 'bg-teal-500/15 text-teal-600 ring-teal-500/25 dark:text-teal-300',
};

const TELEGRAM_NAV_ITEM = {
  id: 'telegram' as const,
  label: 'Telegram',
  icon: Send,
  iconClass: 'bg-sky-500/15 text-sky-600 ring-sky-500/25 dark:text-sky-300',
};

const MAILBOX_NAV_ITEM = {
  id: 'mailbox' as const,
  label: 'Agent mailbox',
  icon: Mailbox,
  iconClass: 'bg-rose-500/15 text-rose-600 ring-rose-500/25 dark:text-rose-300',
};

function initialThreshold(value: number | null | undefined): number {
  return value != null && value > 0 ? value : snapAutoCompactTokens(null);
}

/**
 * Pure form body for the tabbed Bot Settings modal built on the shared
 * `SettingsShell` (exported so SSR unit tests can verify each tab directly).
 */
export function BotSettingsForm({
  bot,
  models,
  api,
  socket,
  botId,
  projectId,
  initialTab = 'general',
  initialSchedules,
  onSchedulesChanged,
  schedulesRefreshKey,
  saving = false,
  error = null,
  defaultConfirmDelete = false,
  onSave,
  onDelete,
  onClose,
}: BotSettingsFormProps) {
  const [activeTab, setActiveTab] = useState<BotSettingsTab>(initialTab);
  const [name, setName] = useState(bot.name);
  const [description, setDescription] = useState(bot.description ?? '');
  const [belongsTo, setBelongsTo] = useState(bot.belongs_to ?? '');
  const [instructions, setInstructions] = useState(bot.instructions);
  const [icon, setIcon] = useState(bot.icon);
  /** Null: the section's model. */
  const [compactorModel, setCompactorModel] = useState<string | null>(bot.compactor_model);
  const [utility, setUtility] = useState(bot.utility ?? 'general');
  const utilityModels = useUtilityModels(api);
  /** A bot's own model belongs to its saved section; the other starts at the default. */
  const pickSection = (next: typeof utility) => {
    setUtility(next);
    setCompactorModel(next === (bot.utility ?? 'general') ? bot.compactor_model : null);
  };
  const [autoCompactTokens, setAutoCompactTokens] = useState<number>(
    initialThreshold(bot.auto_compact_tokens),
  );
  const [autoCompactOnIdle, setAutoCompactOnIdle] = useState(Boolean(bot.auto_compact_on_idle));
  const [keepContext, setKeepContext] = useState(Boolean(bot.context_enabled));
  /** Absent on daemons that predate Bot Context: hide the setting. */
  const contextSupported = bot.context_enabled !== undefined;
  const [quotaResumeEnabled, setQuotaResumeEnabled] = useState(Boolean(bot.quota_resume_enabled));
  /** Absent on daemons that predate proactive quota-reset reminders: hide the setting. */
  const quotaResumeSupported = bot.quota_resume_enabled !== undefined;
  const [keepRecentTurns, setKeepRecentTurns] = useState(String(bot.keep_recent_turns));
  /** Absent on daemons without the Telegram integration. */
  const personal = isPersonalBot(bot);
  const telegramSupported = !personal && bot.telegram_enabled !== undefined;
  const personalTelegram = personal && api !== undefined && botId !== undefined;
  const [permissions, setPermissions] = useState<BotPermissions | null>(bot.permissions ?? null);
  const [deleteFolder, setDeleteFolder] = useState(false);
  const [telegramEnabled, setTelegramEnabled] = useState(Boolean(bot.telegram_enabled));
  const [telegramImportant, setTelegramImportant] = useState(Boolean(bot.telegram_important));
  const [telegramEmoji, setTelegramEmoji] = useState(bot.telegram_emoji ?? '');
  const mailbox = useAgentMailbox(api, personal ? undefined : botId, socket);
  const navGroups = [
    {
      items: [
        ...BOT_NAV_GROUPS[0]!.items,
        ...(personal ? [PERMISSIONS_NAV_ITEM] : []),
        ...(mailbox.available ? [MAILBOX_NAV_ITEM] : []),
        ...(telegramSupported || personalTelegram ? [TELEGRAM_NAV_ITEM] : []),
      ],
    },
  ];
  const [confirmDelete, setConfirmDelete] = useState(defaultConfirmDelete);
  const [deleting, setDeleting] = useState(false);
  const [deleteError, setDeleteError] = useState<string | null>(null);
  const busy = saving || deleting || mailbox.saving;

  useEffect(() => {
    setActiveTab(initialTab);
  }, [initialTab]);

  useEffect(() => {
    setName(bot.name);
    setDescription(bot.description ?? '');
    setBelongsTo(bot.belongs_to ?? '');
    setInstructions(bot.instructions);
    setIcon(bot.icon);
    setCompactorModel(bot.compactor_model);
    setUtility(bot.utility ?? 'general');
    setAutoCompactTokens(initialThreshold(bot.auto_compact_tokens));
    setAutoCompactOnIdle(Boolean(bot.auto_compact_on_idle));
    setKeepContext(Boolean(bot.context_enabled));
    setQuotaResumeEnabled(Boolean(bot.quota_resume_enabled));
    setKeepRecentTurns(String(bot.keep_recent_turns));
    setTelegramEnabled(Boolean(bot.telegram_enabled));
    setTelegramImportant(Boolean(bot.telegram_important));
    setTelegramEmoji(bot.telegram_emoji ?? '');
    setPermissions(bot.permissions ?? null);
  }, [
    bot.auto_compact_on_idle,
    bot.auto_compact_tokens,
    bot.belongs_to,
    bot.compactor_model,
    bot.utility,
    bot.context_enabled,
    bot.description,
    bot.icon,
    bot.instructions,
    bot.keep_recent_turns,
    bot.name,
    bot.telegram_emoji,
    bot.telegram_enabled,
    bot.telegram_important,
    bot.quota_resume_enabled,
    JSON.stringify(bot.permissions ?? null),
  ]);

  const parsedTurns = Number.parseInt(keepRecentTurns, 10);
  const normalizedTurns = Number.isFinite(parsedTurns)
    ? Math.min(20, Math.max(1, parsedTurns))
    : bot.keep_recent_turns;
  const trimmedName = name.trim();
  const normalizedDescription = description.replace(/\s+/g, ' ').trim();
  const normalizedCompactorModel = compactorModel?.trim() || null;
  const normalizedThreshold =
    Number.isFinite(autoCompactTokens) && autoCompactTokens > 0 ? autoCompactTokens : null;

  const permissionsDirty =
    personal && permissions !== null && !samePermissions(permissions, bot.permissions ?? {});

  const isDirty =
    permissionsDirty ||
    trimmedName !== bot.name ||
    normalizedDescription !== (bot.description ?? '') ||
    (personal && belongsTo.trim() !== (bot.belongs_to ?? '')) ||
    icon !== bot.icon ||
    instructions !== bot.instructions ||
    normalizedCompactorModel !== (bot.compactor_model ?? null) ||
    utility !== (bot.utility ?? 'general') ||
    normalizedThreshold !== (bot.auto_compact_tokens ?? null) ||
    autoCompactOnIdle !== Boolean(bot.auto_compact_on_idle) ||
    keepContext !== Boolean(bot.context_enabled) ||
    normalizedTurns !== bot.keep_recent_turns ||
    quotaResumeEnabled !== Boolean(bot.quota_resume_enabled) ||
    (telegramSupported &&
      (telegramEnabled !== Boolean(bot.telegram_enabled) ||
        telegramImportant !== Boolean(bot.telegram_important) ||
        telegramEmoji.trim() !== (bot.telegram_emoji ?? '')));

  const canSave = !busy && trimmedName.length > 0 && (isDirty || mailbox.dirty);
  const resolvedAvatar = resolveBotAvatarDisplay(icon);

  const handleConfirmDelete = async () => {
    if (!onDelete || busy) return;
    setDeleting(true);
    setDeleteError(null);
    try {
      await onDelete(deleteFolder);
      onClose();
    } catch (err) {
      setDeleteError((err as Error).message || 'Could not delete bot');
      setDeleting(false);
    }
  };

  const handleSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!canSave) return;
    if (mailbox.dirty) {
      const ok = await mailbox.save();
      if (!ok) setActiveTab('mailbox');
      // Saved with nothing else to do: close, unless there is an error to read.
      if (!isDirty && ok) onClose();
      if (!ok || !isDirty) return;
    }
    void onSave({
      name: trimmedName,
      description: normalizedDescription,
      ...(personal ? { belongs_to: belongsTo.trim() } : {}),
      icon,
      instructions,
      ...(normalizedCompactorModel !== (bot.compactor_model ?? null)
        ? { compactor_model: normalizedCompactorModel }
        : {}),
      ...(utility !== (bot.utility ?? 'general') ? { utility } : {}),
      auto_compact_tokens: normalizedThreshold,
      auto_compact_on_idle: autoCompactOnIdle,
      ...(contextSupported ? { context_enabled: keepContext } : {}),
      ...(quotaResumeSupported ? { quota_resume_enabled: quotaResumeEnabled } : {}),
      keep_recent_turns: normalizedTurns,
      ...(permissionsDirty && permissions ? { permissions } : {}),
      ...(telegramSupported
        ? {
            telegram_enabled: telegramEnabled,
            telegram_important: telegramImportant,
            telegram_emoji: telegramEmoji.trim(),
          }
        : {}),
    });
  };

  return (
    <SettingsShell
      ariaLabel="Bot settings"
      navAriaLabel="Bot settings sections"
      size="default"
      sidebarWidth="sm"
      groups={navGroups}
      activeId={activeTab}
      onSelect={setActiveTab}
      onClose={onClose}
      phoneContext={trimmedName || bot.name}
      closeDisabled={busy}
      onSubmit={(event) => void handleSubmit(event)}
      showEyebrow
      contentClassName={activeTab === 'avatar' ? 'flex h-full min-h-0 max-w-none flex-col' : undefined}
      header={
        <div className="flex min-w-0 items-center gap-2.5">
          <BotAvatar
            icon={icon}
            sizeClass="h-8 w-8"
            roundedClass="rounded-lg"
            alt={trimmedName || bot.name}
          />
          <div className="min-w-0">
            <div className="truncate text-[13.5px] font-semibold leading-tight text-fg">
              {trimmedName || bot.name}
            </div>
            <div className="truncate text-[11px] text-muted">Bot settings</div>
          </div>
        </div>
      }
      footer={
        (activeTab === 'schedules' || activeTab === 'mailbox' || (personalTelegram && activeTab === 'telegram')) && !isDirty && !mailbox.dirty ? (
          <button
            type="button"
            onClick={onClose}
            disabled={busy}
            className="rounded-xl bg-fg/[0.06] px-4 py-2 text-[12.5px] font-medium text-fg ring-1 ring-fg/[0.08] transition-colors hover:bg-fg/[0.1] disabled:opacity-50"
          >
            Done
          </button>
        ) : (
          <>
            <button
              type="button"
              onClick={onClose}
              disabled={busy}
              className="rounded-xl bg-fg/[0.05] px-3.5 py-2 text-[12.5px] font-medium text-muted transition-colors hover:bg-fg/[0.09] hover:text-fg disabled:opacity-50"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={!canSave}
              className="inline-flex items-center gap-1.5 rounded-xl bg-accent px-4 py-2 text-[12.5px] font-medium text-accent-fg shadow-xs transition-opacity hover:opacity-90 disabled:opacity-50"
            >
              {saving || mailbox.saving ? <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden /> : null}
              Save settings
            </button>
          </>
        )
      }
    >
      <div className={activeTab === 'avatar' ? 'flex min-h-0 flex-1 flex-col gap-3' : 'space-y-6'}>
        {error ? <Notice tone="danger">{error}</Notice> : null}

        {activeTab === 'general' ? (
          <>
            <SectionHeader
              title="General"
              description="Name and permanent context instructions."
            />

            <SettingsGroup title="Identity">
              <div className="px-4 py-3.5 sm:px-5">
                <label htmlFor="bot-settings-name" className="mb-1.5 block text-[13px] font-medium text-fg">
                  Name
                </label>
                <input
                  id="bot-settings-name"
                  type="text"
                  maxLength={48}
                  disabled={saving}
                  value={name}
                  onChange={(event) => setName(event.target.value)}
                  placeholder="Bot name"
                  className={INPUT_CLASS}
                />
                {trimmedName.length === 0 ? (
                  <p className="mt-1.5 text-[11.5px] text-danger">Bot name cannot be empty.</p>
                ) : (
                  <p className="mt-1.5 text-[11.5px] text-muted">Up to 48 characters.</p>
                )}
              </div>
            </SettingsGroup>

            {personal && api && botId ? (
              <PrivateChatSetting
                api={api}
                botId={botId}
                name={bot.name}
                isPrivate={Boolean(bot.private)}
                noticePending={bot.private_notice_pending}
              />
            ) : null}

            <SettingsGroup title="Behavior">
              {quotaResumeSupported ? (
                <label
                  htmlFor="bot-quota-resume"
                  className="flex cursor-pointer items-start gap-3 px-4 py-3 transition-colors hover:bg-fg/[0.02] sm:px-5"
                >
                  <input
                    id="bot-quota-resume"
                    type="checkbox"
                    checked={quotaResumeEnabled}
                    disabled={saving}
                    onChange={(event) => setQuotaResumeEnabled(event.target.checked)}
                    className="mt-0.5 h-4 w-4 shrink-0 rounded accent-[rgb(var(--accent))]"
                  />
                  <span className="min-w-0 space-y-0.5">
                    <span className="block text-[13.5px] font-medium text-fg">
                      Proactive quota-reset reminder
                    </span>
                    <span className="block text-[12px] leading-snug text-muted">
                      When 5h quota reaches 90% while this bot is running or waiting on active sessions or subagents, automatically schedule a one-time follow-up after the reset.
                    </span>
                  </span>
                </label>
              ) : null}

              <label
                htmlFor="bot-auto-compact-idle"
                className="flex cursor-pointer items-start gap-3 px-4 py-3 transition-colors hover:bg-fg/[0.02] sm:px-5"
              >
                <input
                  id="bot-auto-compact-idle"
                  type="checkbox"
                  checked={autoCompactOnIdle}
                  disabled={saving}
                  onChange={(event) => setAutoCompactOnIdle(event.target.checked)}
                  className="mt-0.5 h-4 w-4 shrink-0 rounded accent-[rgb(var(--accent))]"
                />
                <span className="min-w-0 space-y-0.5">
                  <span className="block text-[13.5px] font-medium text-fg">
                    Auto-compact after 1 hour of inactivity
                  </span>
                  <span className="block text-[12px] leading-snug text-muted">
                    Compacts once after 1h idle so an expired cache isn&apos;t reloaded in full; won&apos;t re-compact until a new message arrives.
                  </span>
                </span>
              </label>

              {contextSupported ? (
                <label
                  htmlFor="bot-keep-context"
                  className="flex cursor-pointer items-start gap-3 px-4 py-3 transition-colors hover:bg-fg/[0.02] sm:px-5"
                >
                  <input
                    id="bot-keep-context"
                    type="checkbox"
                    checked={keepContext}
                    disabled={saving}
                    onChange={(event) => setKeepContext(event.target.checked)}
                    className="mt-0.5 h-4 w-4 shrink-0 rounded accent-[rgb(var(--accent))]"
                  />
                  <span className="min-w-0 space-y-0.5">
                    <span className="block text-[13.5px] font-medium text-fg">{CONTEXT_SETTING_TITLE}</span>
                    <span className="block text-[12px] leading-snug text-muted">{CONTEXT_SETTING_HELP}</span>
                  </span>
                </label>
              ) : null}
            </SettingsGroup>

            <SettingsGroup title="Details">
              {personal ? (
                <div className="px-4 py-3.5 sm:px-5">
                  <BelongsToField
                    id="bot-settings-belongs-to"
                    value={belongsTo}
                    onChange={setBelongsTo}
                    disabled={busy}
                    inputClass={INPUT_CLASS}
                    labelClass="mb-1.5 block text-[13px] font-medium text-fg"
                  />
                </div>
              ) : null}
              <div className="px-4 py-3.5 sm:px-5">
                <label
                  htmlFor="bot-settings-description"
                  className="mb-1.5 block text-[13px] font-medium text-fg"
                >
                  Description
                </label>
                <input
                  id="bot-settings-description"
                  type="text"
                  maxLength={160}
                  disabled={busy}
                  value={description}
                  onChange={(event) => setDescription(event.target.value)}
                  placeholder="What is this bot for?"
                  className={INPUT_CLASS}
                />
                <p className="mt-1.5 text-[11.5px] text-muted">
                  Shown in the sidebar. Instructions control behaviour.
                </p>
              </div>

              <div className="px-4 py-3.5 sm:px-5">
                <label
                  htmlFor="bot-settings-instructions"
                  className="mb-1.5 block text-[13px] font-medium text-fg"
                >
                  Instructions
                </label>
                <textarea
                  id="bot-settings-instructions"
                  rows={10}
                  disabled={busy}
                  value={instructions}
                  onChange={(event) => setInstructions(event.target.value)}
                  placeholder="Define this bot's purpose and operating rules..."
                  className={`${INPUT_CLASS} min-h-[210px] resize-y leading-relaxed`}
                />
                <p className="mt-1.5 text-[11.5px] text-muted">
                  Permanent instructions included in this bot&apos;s context.
                </p>
              </div>
            </SettingsGroup>

            {onDelete ? (
              <SettingsGroup title="Danger zone">
                <div className="bg-danger/[0.04] px-4 py-4 sm:px-5">
                  <div className="flex flex-wrap items-start justify-between gap-3">
                    <div className="min-w-0 flex-1 space-y-0.5">
                      <div className="text-[13.5px] font-medium text-danger">Delete bot</div>
                      <p className="text-[12.5px] leading-snug text-muted">
                        Delete this bot and its session history. This cannot be undone.
                      </p>
                    </div>
                    {!confirmDelete ? (
                      <button
                        type="button"
                        disabled={busy}
                        onClick={() => {
                          setDeleteError(null);
                          setConfirmDelete(true);
                        }}
                        className="inline-flex shrink-0 items-center gap-1.5 rounded-xl bg-danger/12 px-3 py-1.5 text-[12px] font-medium text-danger ring-1 ring-danger/25 transition-colors hover:bg-danger/20 disabled:opacity-50"
                      >
                        <Trash2 className="h-3.5 w-3.5" aria-hidden />
                        Delete bot
                      </button>
                    ) : null}
                  </div>

                  {confirmDelete ? (
                    <div
                      role="group"
                      aria-label="Confirm bot deletion"
                      className="mt-3 space-y-3 rounded-xl bg-panel/80 p-3.5 ring-1 ring-danger/25"
                    >
                      <p className="text-[12.5px] text-fg">
                        Permanently delete <span className="font-semibold">{bot.name}</span> and its session?
                      </p>
                      {personal && bot.folder ? (
                        <DeleteFolderChoice
                          folder={bot.folder}
                          canDelete={Boolean(bot.folder_created)}
                          checked={deleteFolder}
                          onChange={setDeleteFolder}
                          disabled={deleting}
                        />
                      ) : null}
                      {deleteError ? (
                        <p role="alert" className="text-[11.5px] text-danger">
                          {deleteError}
                        </p>
                      ) : null}
                      <div className="flex items-center justify-end gap-2">
                        <button
                          type="button"
                          disabled={deleting}
                          onClick={() => {
                            setDeleteError(null);
                            setConfirmDelete(false);
                          }}
                          className="rounded-xl bg-fg/[0.05] px-3 py-1.5 text-[12px] font-medium text-muted transition-colors hover:bg-fg/[0.09] hover:text-fg disabled:opacity-50"
                        >
                          Cancel
                        </button>
                        <button
                          type="button"
                          disabled={deleting}
                          onClick={() => void handleConfirmDelete()}
                          className="inline-flex items-center gap-1.5 rounded-xl bg-danger px-3 py-1.5 text-[12px] font-medium text-white transition-opacity hover:opacity-90 disabled:opacity-50"
                        >
                          {deleting ? (
                            <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden />
                          ) : (
                            <Trash2 className="h-3.5 w-3.5" aria-hidden />
                          )}
                          {deleting ? 'Deleting…' : 'Confirm delete'}
                        </button>
                      </div>
                    </div>
                  ) : null}
                </div>
              </SettingsGroup>
            ) : null}
          </>
        ) : null}

        {activeTab === 'avatar' ? (
          <>
            <div className="flex shrink-0 items-center gap-3.5 rounded-2xl bg-fg/[0.03] px-4 py-3 ring-1 ring-fg/[0.06]">
              <BotAvatar
                icon={icon}
                sizeClass="h-14 w-14"
                roundedClass="rounded-xl"
                alt={trimmedName || bot.name}
                className="shadow-sm ring-1 ring-fg/[0.08]"
              />
              <div className="min-w-0 flex-1">
                <h2 className="truncate text-[14.5px] font-semibold leading-tight text-fg">
                  {trimmedName || bot.name}
                </h2>
                <div className="mt-1 flex flex-wrap items-center gap-2">
                  <span className="truncate text-[12px] text-muted">
                    {resolvedAvatar.label}
                  </span>
                  <span className="rounded-full bg-fg/[0.065] px-2 py-0.5 text-[10.5px] font-medium text-muted ring-1 ring-fg/[0.07]">
                    {resolvedAvatar.categoryLabel}
                  </span>
                </div>
              </div>
            </div>

            <BotAvatarPicker
              threeD={personal}
              value={icon}
              onChange={setIcon}
              fillHeight
            />
          </>
        ) : null}

        {activeTab === 'compaction' ? (
          <>
            <SectionHeader
              title="Utility model"
              description="The model that works in the background for this bot, and when long chats are shortened."
            />

            <SettingsGroup title="General or Private">
              <div className="space-y-3 px-4 py-3.5 sm:px-5">
                <UtilityModelField
                  section={utility}
                  onSection={pickSection}
                  own={compactorModel}
                  onOwn={setCompactorModel}
                  saved={utilityModels}
                  models={models}
                  disabled={saving}
                  onLeave={onClose}
                />
                <p className="text-xs leading-snug text-muted">
                  It shortens the chat and writes notes and handoffs. The chat itself still goes to the chat&apos;s
                  model.
                </p>
              </div>
            </SettingsGroup>

            <SettingsGroup title="Shortening long chats">
              <div className="px-4 py-4 sm:px-5">
                <AutoCompactSlider
                  id="bot-auto-compact"
                  label="Shorten a chat when it reaches"
                  value={autoCompactTokens}
                  onChange={setAutoCompactTokens}
                  disabled={saving}
                />
              </div>

              <SettingRow title="Keep recent turns" hint="The latest turns stay word for word (1–20).">
                <input
                  id="bot-keep-turns"
                  aria-label="Keep recent turns"
                  type="number"
                  min={1}
                  max={20}
                  disabled={saving}
                  value={keepRecentTurns}
                  onChange={(event) => setKeepRecentTurns(event.target.value)}
                  className={`${INPUT_CLASS} min-h-[44px] w-24 tabular-nums can-hover:min-h-[38px]`}
                />
              </SettingRow>
            </SettingsGroup>
          </>
        ) : null}

        {activeTab === 'telegram' && personalTelegram ? <PersonalTelegramPage api={api} botId={botId} /> : null}

        {activeTab === 'telegram' && telegramSupported ? (
          <>
            <SectionHeader
              title="Telegram"
              description="Chat with this bot from your linked Telegram account."
            />

            <SettingsGroup title="Messages">
              <label
                htmlFor="bot-telegram-enabled"
                className="flex cursor-pointer items-start gap-3 px-4 py-3.5 transition-colors hover:bg-fg/[0.02] sm:px-5"
              >
                <input
                  id="bot-telegram-enabled"
                  type="checkbox"
                  checked={telegramEnabled}
                  disabled={saving}
                  onChange={(event) => setTelegramEnabled(event.target.checked)}
                  className="mt-0.5 h-4 w-4 shrink-0 rounded accent-[rgb(var(--accent))]"
                />
                <span className="min-w-0 space-y-0.5">
                  <span className="block text-[13.5px] font-medium text-fg">Telegram</span>
                  <span className="block text-[12.5px] leading-snug text-muted">
                    List this bot in Telegram and let it send and receive messages and files. Its
                    questions and permission requests can be answered there. Connect the Telegram bot
                    in Settings, Integrations.
                  </span>
                </span>
              </label>

              <label
                htmlFor="bot-telegram-important"
                className="flex cursor-pointer items-start gap-3 px-4 py-3.5 transition-colors hover:bg-fg/[0.02] sm:px-5"
              >
                <input
                  id="bot-telegram-important"
                  type="checkbox"
                  checked={telegramImportant}
                  disabled={saving || !telegramEnabled}
                  onChange={(event) => setTelegramImportant(event.target.checked)}
                  className="mt-0.5 h-4 w-4 shrink-0 rounded accent-[rgb(var(--accent))]"
                />
                <span className="min-w-0 space-y-0.5">
                  <span className="block text-[13.5px] font-medium text-fg">
                    Also message me about important events
                  </span>
                  <span className="block text-[12.5px] leading-snug text-muted">
                    The bot may write on its own when something matters while you are away, and its
                    questions and permission requests are sent even when you started the work here.
                  </span>
                </span>
              </label>

              <SettingRow
                title="Emoji"
                hint="Shown before the bot's name. Empty uses the one matching its avatar."
              >
                <input
                  id="bot-telegram-emoji"
                  type="text"
                  aria-label="Telegram emoji"
                  maxLength={16}
                  disabled={saving}
                  value={telegramEmoji}
                  onChange={(event) => setTelegramEmoji(event.target.value)}
                  placeholder={bot.telegram_default_emoji}
                  className={`${INPUT_CLASS} min-h-[38px] w-24 text-center`}
                />
              </SettingRow>
            </SettingsGroup>
          </>
        ) : null}

        {activeTab === 'permissions' && personal ? (
          <BotPermissionsTab
            api={api}
            model={bot.selected_model}
            folder={bot.folder}
            value={permissions}
            onChange={setPermissions}
            disabled={saving}
            folderAccess={
              api && botId ? (
                <FolderAccess api={api} botId={botId} botName={bot.name} botIcon={bot.icon} socket={socket} />
              ) : null
            }
          />
        ) : null}

        {activeTab === 'mailbox' ? <AgentMailboxSection state={mailbox} disabled={saving || deleting} /> : null}

        {activeTab === 'schedules' ? (
          api && botId ? (
            <BotSchedulesTab
              api={api}
              botId={botId}
              projectId={projectId ?? ''}
              initialSchedules={initialSchedules}
              onSchedulesChanged={onSchedulesChanged}
              refreshKey={schedulesRefreshKey}
            />
          ) : (
            <>
              <SectionHeader
                title="Schedules"
                description="Recurring prompts and one-off runs triggered automatically for this bot."
              />
              <Notice>Schedules are unavailable in this context.</Notice>
            </>
          )
        ) : null}
      </div>
    </SettingsShell>
  );
}

/**
 * Centered tabbed modal dialog for editing a bot's name, instructions, avatar,
 * and utility model settings. Rendered via a portal to `document.body`.
 */
export function BotSettingsModal({ open, ...props }: BotSettingsModalProps) {
  if (!open) return null;
  return <BotSettingsForm {...props} />;
}
