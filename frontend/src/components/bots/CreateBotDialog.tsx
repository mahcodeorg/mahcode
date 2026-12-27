import { Loader2, X } from 'lucide-react';
import { useEffect, useState, type FormEvent } from 'react';
import {
  BOT_COLORS,
  DEFAULT_AUTO_COMPACT_TOKENS,
  PERSONAL_AUTO_COMPACT_TOKENS,
  isPersonalBot,
  type BotPermissions,
  type BotView,
  type CreatePersonalBotRequest,
} from '../../api/bots';
import type { ApiClient } from '../../api/http';
import type { ModelInfo } from '../../api/types';
import type { UtilitySection } from '../../api/utilityModels';
import { useUtilityModels } from '../../hooks/useUtilityModels';
import { UtilityModelField } from '../utility/UtilityModelField';
import { ModelPicker } from '../session/ModelPicker';
import { CONTEXT_SETTING_HELP, CONTEXT_SETTING_TITLE } from '../session/overview/context/contextText';
import { AutoCompactSlider } from './AutoCompactSlider';
import { BelongsToField } from './BelongsToField';
import { BotAvatar } from './BotAvatar';
import { BotAvatarPicker } from './BotAvatarPicker';
import { BOT_AVATAR_FIRST_ID, botColorStyle } from './botVisuals';
import { PermissionSwitches } from './PermissionSwitches';
import { defaultPermissions } from './permissionState';
import { PersonalFolderField } from './PersonalFolderField';
import { exampleFolder } from '../../lib/paths';
import { useServerOs } from '../../lib/useServerOs';
import { usePermissionList } from './usePermissionList';

export const MAX_BOT_NAME_CHARS = 48;
const FORK_SUFFIX = ' (fork)';

/** Builds `<name> (fork)` clamped to `MAX_BOT_NAME_CHARS` while preserving ` (fork)`. */
export function formatForkBotName(sourceName: string): string {
  const trimmed = sourceName.trim();
  const maxBase = MAX_BOT_NAME_CHARS - FORK_SUFFIX.length;
  const base = Array.from(trimmed).slice(0, maxBase).join('').trimEnd();
  return `${base}${FORK_SUFFIX}`;
}

export interface CreateBotDialogProps {
  open: boolean;
  /** Create a personal bot: adds its folder and permission switches. */
  personal?: boolean;
  /** When set, pre-populates the dialog to fork this bot. */
  forkFrom?: BotView | null;
  /** Loads the permission switches of a personal bot. */
  api?: ApiClient;
  projectLabel?: string;
  models?: readonly ModelInfo[];
  /** False when the daemon predates Bot Context. */
  contextSupported?: boolean;
  /** False when the daemon predates proactive quota-reset reminders. */
  quotaResumeSupported?: boolean;
  pending?: boolean;
  error?: string | null;
  onSubmit: (request: CreatePersonalBotRequest) => void | Promise<void>;
  onCancel: () => void;
}

const INPUT_CLASS =
  'w-full rounded-lg border border-input-border bg-surface px-2.5 py-1.5 text-[13px] text-fg placeholder:text-faint focus:border-accent/70 focus:outline-none';
const LABEL_CLASS = 'mb-1 block text-[11px] font-medium text-muted';

/** Modal dialog for creating a project bot or a personal bot. */
export function CreateBotDialog({
  open,
  personal = false,
  forkFrom = null,
  api,
  projectLabel,
  models = [],
  contextSupported = true,
  quotaResumeSupported = true,
  pending = false,
  error = null,
  onSubmit,
  onCancel,
}: CreateBotDialogProps) {
  const isFork = forkFrom !== null;
  const isPersonal = Boolean(personal || (forkFrom && isPersonalBot(forkFrom)));
  const defaultIcon = `avatar:${BOT_AVATAR_FIRST_ID}`;
  const [name, setName] = useState('');
  const [description, setDescription] = useState('');
  const [icon, setIcon] = useState<string>(defaultIcon);
  const [color, setColor] = useState<string>('purple');
  const [instructions, setInstructions] = useState('');
  const [model, setModel] = useState('');
  /** Null until moved, so the daemon can fit a personal bot's to its model. */
  const [threshold, setThreshold] = useState<number | null>(null);
  const autoCompactTokens = threshold ?? (isPersonal ? PERSONAL_AUTO_COMPACT_TOKENS : DEFAULT_AUTO_COMPACT_TOKENS);
  const [belongsTo, setBelongsTo] = useState('');
  const [autoCompactOnIdle, setAutoCompactOnIdle] = useState(true);
  const [keepContext, setKeepContext] = useState(true);
  const [quotaResumeEnabled, setQuotaResumeEnabled] = useState(true);

  const [folder, setFolder] = useState<string | null>(null);
  const os = useServerOs(api, open && personal);
  /** Null until a switch is touched, so the daemon's defaults show. */
  const [chosen, setChosen] = useState<BotPermissions | null>(null);
  const permissionList = usePermissionList(api, model, open && isPersonal);
  const permissions = chosen ?? defaultPermissions(permissionList.items);
  const utility = useUtilityModels(api, open);
  /** Null until picked, so the default for new bots (or the source's) holds. */
  const [pickedUtility, setPickedUtility] = useState<UtilitySection | null>(null);
  const utilitySection =
    pickedUtility ??
    forkFrom?.utility ??
    (isPersonal ? utility?.new_personal_bots : utility?.new_project_bots) ??
    'general';

  /** Undefined until touched, so a fork keeps its source's own model. */
  const [pickedOwn, setPickedOwn] = useState<string | null | undefined>(undefined);
  const ownModel = pickedOwn === undefined ? (forkFrom?.compactor_model ?? null) : pickedOwn;
  const pickSection = (next: UtilitySection) => {
    setPickedUtility(next);
    // The source's own model belongs to its section; any other starts at the default.
    setPickedOwn(forkFrom && next === (forkFrom.utility ?? 'general') ? undefined : null);
  };

  useEffect(() => {
    if (!open) return;
    setPickedUtility(null);
    setPickedOwn(undefined);
    if (forkFrom) {
      const forkPersonal = isPersonalBot(forkFrom);
      setFolder(null);
      setChosen(forkPersonal ? (forkFrom.permissions ?? null) : null);
      setName(formatForkBotName(forkFrom.name));
      setDescription(forkFrom.description ?? '');
      setIcon(forkFrom.icon);
      setColor(forkFrom.color);
      setInstructions(forkFrom.instructions);
      setModel(forkFrom.selected_model ?? '');
      setThreshold(
        forkFrom.auto_compact_tokens ??
          (forkPersonal ? PERSONAL_AUTO_COMPACT_TOKENS : DEFAULT_AUTO_COMPACT_TOKENS),
      );
      setBelongsTo(forkPersonal ? (forkFrom.belongs_to ?? '') : '');
      setAutoCompactOnIdle(forkFrom.auto_compact_on_idle);
      setKeepContext(forkFrom.context_enabled ?? true);
      setQuotaResumeEnabled(forkFrom.quota_resume_enabled ?? true);
      return;
    }
    setFolder(null);
    setChosen(null);
    setName('');
    setDescription('');
    setIcon(defaultIcon);
    setColor('purple');
    setInstructions('');
    setModel('');
    setThreshold(null);
    setBelongsTo('');
    setAutoCompactOnIdle(true);
    setKeepContext(true);
    setQuotaResumeEnabled(true);
  }, [open, forkFrom]);

  if (!open) return null;

  const canSubmit =
    name.trim().length > 0 && !pending && (folder === null || folder.trim().length > 0);

  const handleSubmit = (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault();
    if (!canSubmit) return;
    const req: CreatePersonalBotRequest = {
      name: name.trim(),
      icon,
      color,
      ...(isPersonal && threshold === null ? {} : { auto_compact_tokens: autoCompactTokens }),
      auto_compact_on_idle: autoCompactOnIdle,
    };
    const trimmedDescription = description.trim();
    if (trimmedDescription) req.description = trimmedDescription;
    const trimmedInstructions = instructions.trim();
    if (trimmedInstructions) req.instructions = trimmedInstructions;
    if (model.trim()) req.model = model.trim();
    if (pickedUtility) req.utility = pickedUtility;
    // A fork copies the source's own model unless told otherwise; empty clears it.
    if (pickedOwn) req.compactor_model = pickedOwn;
    else if (pickedOwn === null && forkFrom?.compactor_model) req.compactor_model = '';
    if (contextSupported) req.context_enabled = keepContext;
    if (quotaResumeSupported) req.quota_resume_enabled = quotaResumeEnabled;
    if (isPersonal) {
      if (belongsTo.trim()) req.belongs_to = belongsTo.trim();
      if (folder !== null) req.folder = folder.trim();
      if (chosen) req.permissions = chosen;
    }
    void onSubmit(req);
  };

  const dialogLabel = isFork
    ? isPersonal
      ? 'Fork personal bot'
      : 'Fork bot'
    : isPersonal
      ? 'New personal bot'
      : 'New project bot';
  const dialogTitle = isFork
    ? isPersonal
      ? 'Fork personal bot'
      : 'Fork bot'
    : isPersonal
      ? 'New personal bot'
      : 'New bot';

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label={dialogLabel}
      className="kb-dialog fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4"
      onClick={(e) => {
        if (e.target === e.currentTarget && !pending) onCancel();
      }}
    >
      <div className="kb-max scroll-thin max-h-[90dvh] w-full max-w-2xl overflow-y-auto rounded-xl border border-border bg-[rgb(var(--panel))] shadow-2xl">
        <div className="flex items-center justify-between border-b border-border px-4 py-3">
          <div>
            <h2 className="text-[14px] font-semibold text-fg">{dialogTitle}</h2>
            {projectLabel ? <p className="text-[11px] text-muted">{projectLabel}</p> : null}
          </div>
          <button
            type="button"
            onClick={onCancel}
            disabled={pending}
            aria-label="Close"
            className="flex h-6 w-6 items-center justify-center rounded-md text-muted transition-colors hover:bg-fg/10 hover:text-fg disabled:opacity-50"
          >
            <X size={14} />
          </button>
        </div>

        <form onSubmit={handleSubmit} className="space-y-3.5 p-4">
          <div className="flex items-end gap-3">
            <BotAvatar
              icon={icon}
              sizeClass="h-16 w-16"
              alt="Selected bot avatar"
            />
            <div className="min-w-0 flex-1">
              <label htmlFor="bot-name-input" className={LABEL_CLASS}>
                Name
              </label>
              <input
                id="bot-name-input"
                type="text"
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder={isPersonal ? 'Sam\u2019s assistant' : 'Release Manager'}
                maxLength={MAX_BOT_NAME_CHARS}
                autoFocus
                className={INPUT_CLASS}
              />
            </div>
          </div>

          {isPersonal ? (
            <BelongsToField
              id="bot-belongs-to"
              value={belongsTo}
              onChange={setBelongsTo}
              disabled={pending}
              inputClass={INPUT_CLASS}
              labelClass={LABEL_CLASS}
            />
          ) : null}

          <div className="divide-y divide-border/60 rounded-lg border border-border/70 bg-surface/50">
            {quotaResumeSupported ? (
              <label
                htmlFor="bot-create-quota-resume"
                className="flex cursor-pointer items-start gap-2.5 px-3 py-2 transition-colors hover:bg-fg/[0.02]"
              >
                <input
                  id="bot-create-quota-resume"
                  type="checkbox"
                  checked={quotaResumeEnabled}
                  disabled={pending}
                  onChange={(e) => setQuotaResumeEnabled(e.target.checked)}
                  className="mt-0.5 h-3.5 w-3.5 shrink-0 accent-[rgb(var(--accent))]"
                />
                <span className="min-w-0 space-y-0.5">
                  <span className="block text-[12px] font-medium text-fg">
                    Proactive quota-reset reminder
                  </span>
                  <span className="block text-[10px] leading-snug text-faint">
                    When 5h quota reaches 90% while this bot is running or waiting on active sessions or subagents, automatically schedule a one-time follow-up after the reset.
                  </span>
                </span>
              </label>
            ) : null}

            <label
              htmlFor="bot-create-auto-compact-idle"
              className="flex cursor-pointer items-start gap-2.5 px-3 py-2 transition-colors hover:bg-fg/[0.02]"
            >
              <input
                id="bot-create-auto-compact-idle"
                type="checkbox"
                checked={autoCompactOnIdle}
                disabled={pending}
                onChange={(e) => setAutoCompactOnIdle(e.target.checked)}
                className="mt-0.5 h-3.5 w-3.5 shrink-0 accent-[rgb(var(--accent))]"
              />
              <span className="min-w-0 space-y-0.5">
                <span className="block text-[12px] font-medium text-fg">
                  Auto-compact after 1 hour of inactivity
                </span>
                <span className="block text-[10px] leading-snug text-faint">
                  Compacts once after 1h idle so an expired cache isn&apos;t reloaded in full; won&apos;t re-compact until a new message arrives.
                </span>
              </span>
            </label>

            {contextSupported ? (
              <label
                htmlFor="bot-create-keep-context"
                className="flex cursor-pointer items-start gap-2.5 px-3 py-2 transition-colors hover:bg-fg/[0.02]"
              >
                <input
                  id="bot-create-keep-context"
                  type="checkbox"
                  checked={keepContext}
                  disabled={pending}
                  onChange={(e) => setKeepContext(e.target.checked)}
                  className="mt-0.5 h-3.5 w-3.5 shrink-0 accent-[rgb(var(--accent))]"
                />
                <span className="min-w-0 space-y-0.5">
                  <span className="block text-[12px] font-medium text-fg">{CONTEXT_SETTING_TITLE}</span>
                  <span className="block text-[10px] leading-snug text-faint">{CONTEXT_SETTING_HELP}</span>
                </span>
              </label>
            ) : null}
          </div>

          <div>
            <label htmlFor="bot-description-input" className={LABEL_CLASS}>
              Description <span className="font-normal text-faint">(optional)</span>
            </label>
            <input
              id="bot-description-input"
              type="text"
              value={description}
              onChange={(e) => setDescription(e.target.value)}
              placeholder="What is this bot for?"
              maxLength={160}
              className={INPUT_CLASS}
            />
          </div>

          <div>
            <span className={LABEL_CLASS}>Avatar</span>
            <BotAvatarPicker value={icon} onChange={setIcon} threeD={isPersonal} />
          </div>

          <div>
            <span className={LABEL_CLASS}>Color</span>
            <div className="flex flex-wrap gap-1.5" role="radiogroup" aria-label="Bot color">
              {BOT_COLORS.map((item) => {
                const style = botColorStyle(item);
                const selected = color === item;
                return (
                  <button
                    key={item}
                    type="button"
                    role="radio"
                    aria-checked={selected}
                    aria-label={style.label}
                    title={style.label}
                    onClick={() => setColor(item)}
                    className={`flex h-7 w-7 items-center justify-center rounded-lg border transition-all ${
                      selected ? 'border-fg ring-2 ring-accent/50' : 'border-border hover:border-faint'
                    }`}
                  >
                    <span className={`h-3.5 w-3.5 rounded-full ${style.swatch}`} aria-hidden />
                  </button>
                );
              })}
            </div>
          </div>

          <div>
            <label htmlFor="bot-instructions-input" className={LABEL_CLASS}>
              Instructions
            </label>
            <textarea
              id="bot-instructions-input"
              rows={3}
              value={instructions}
              onChange={(e) => setInstructions(e.target.value)}
              placeholder={
                isPersonal
                  ? 'Help with homework, keep the shopping list, remind me about appointments.'
                  : 'Track release readiness across workspaces, summarize PRs, and escalate blockers.'
              }
              className={`${INPUT_CLASS} resize-y`}
            />
            <p className="mt-1 text-[10px] text-faint">How the bot behaves. Included in its context.</p>
          </div>

          <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
            <div className="min-w-0">
              <span className={LABEL_CLASS}>Model</span>
              <div className="flex items-center gap-1.5 rounded-lg border border-input-border bg-surface px-1 py-0.5">
                <ModelPicker
                  models={[...models]}
                  value={model || null}
                  onChange={(next) => setModel(next)}
                  placement="up"
                  disabled={pending}
                  className="min-w-0 flex-1"
                />
                {model ? (
                  <button
                    type="button"
                    disabled={pending}
                    onClick={() => setModel('')}
                    className="shrink-0 rounded-md px-2 py-1 text-[11px] font-medium text-muted transition-colors hover:bg-fg/10 hover:text-fg disabled:opacity-50"
                  >
                    Clear
                  </button>
                ) : null}
              </div>
              <p className="mt-1 text-[10px] text-faint">Leave unset to use the default model.</p>
            </div>

            <div className="min-w-0">
              <AutoCompactSlider
                id="bot-compact-threshold"
                label="Auto-compact threshold"
                value={autoCompactTokens}
                onChange={setThreshold}
                disabled={pending}
              />
            </div>
          </div>

          {utility ? (
            <div>
              <span className={LABEL_CLASS}>Utility model</span>
              <UtilityModelField
                section={utilitySection}
                onSection={pickSection}
                own={ownModel}
                onOwn={setPickedOwn}
                saved={utility}
                models={models}
                disabled={pending}
                onLeave={onCancel}
              />
              <p className="mt-1 text-[10px] text-faint">Does this bot&apos;s background work: shortening, notes, handoffs.</p>
            </div>
          ) : null}

          {isPersonal ? (
            <>
              <PersonalFolderField value={folder} onChange={setFolder} disabled={pending} example={exampleFolder(os, 'Documents', 'family')} />
              <div>
                <span className={LABEL_CLASS}>Permissions</span>
                <div className="rounded-lg border border-border/70 bg-surface/50">
                  <PermissionSwitches
                    items={permissionList.items}
                    value={permissions}
                    onChange={setChosen}
                    disabled={pending}
                    error={permissionList.error}
                  />
                </div>
              </div>
            </>
          ) : null}

          {error ? (
            <p role="alert" className="rounded-lg border border-danger/40 bg-danger/10 px-2.5 py-1.5 text-[12px] text-danger">
              {error}
            </p>
          ) : null}

          <div className="flex items-center justify-end gap-2 pt-1">
            <button
              type="button"
              onClick={onCancel}
              disabled={pending}
              className="rounded-lg border border-border px-3 py-1.5 text-[12px] font-medium text-muted transition-colors hover:bg-fg/5 hover:text-fg disabled:opacity-50"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={!canSubmit}
              className="inline-flex items-center gap-1.5 rounded-lg bg-accent px-3 py-1.5 text-[12px] font-medium text-accent-fg transition-opacity hover:opacity-90 disabled:opacity-50"
            >
              {pending ? <Loader2 size={12} className="animate-spin" /> : null}
              {isFork ? 'Fork bot' : 'Create bot'}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
