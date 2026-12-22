import { clsx } from 'clsx';
import { FileText, Loader2, Palette, SlidersHorizontal, Trash2, X } from 'lucide-react';
import { useEffect, useState, type ComponentType, type FormEvent } from 'react';
import { createPortal } from 'react-dom';
import type { BotView, PatchBotRequest } from '../../../api/bots';
import type { ModelInfo } from '../../../api/types';
import { AutoCompactSlider, snapAutoCompactTokens } from '../../bots/AutoCompactSlider';
import { BotAvatar } from '../../bots/BotAvatar';
import { BotAvatarPicker } from '../../bots/BotAvatarPicker';
import { BOT_AVATAR_COUNT, parseBotAvatarIndex } from '../../bots/botVisuals';
import { ModelPicker } from '../ModelPicker';

export type BotSettingsTab = 'general' | 'avatar' | 'compaction';

export type BotSettingsPatch = Pick<
  PatchBotRequest,
  | 'name'
  | 'icon'
  | 'instructions'
  | 'compactor_model'
  | 'auto_compact_tokens'
  | 'auto_compact_on_idle'
  | 'keep_recent_turns'
>;

export type BotSettingsBot = Pick<
  BotView,
  | 'name'
  | 'icon'
  | 'instructions'
  | 'compactor_model'
  | 'auto_compact_tokens'
  | 'auto_compact_on_idle'
  | 'keep_recent_turns'
>;

export interface BotSettingsModalProps {
  open: boolean;
  bot: BotSettingsBot;
  models: readonly ModelInfo[];
  initialTab?: BotSettingsTab;
  saving?: boolean;
  error?: string | null;
  onSave: (patch: BotSettingsPatch) => void | Promise<void>;
  onDelete?: () => void | Promise<void>;
  onClose: () => void;
}

export interface BotSettingsFormProps {
  bot: BotSettingsBot;
  models: readonly ModelInfo[];
  initialTab?: BotSettingsTab;
  saving?: boolean;
  error?: string | null;
  defaultConfirmDelete?: boolean;
  onSave: (patch: BotSettingsPatch) => void | Promise<void>;
  onDelete?: () => void | Promise<void>;
  onClose: () => void;
}

const INPUT_CLASS =
  'w-full rounded-lg border border-input-border bg-surface px-2.5 py-1.5 text-[13px] text-fg placeholder:text-faint focus:border-accent/70 focus:outline-none';
const LABEL_CLASS = 'mb-1 block text-[11px] font-medium text-muted';

const NAV_TABS: ReadonlyArray<{
  id: BotSettingsTab;
  label: string;
  description: string;
  icon: ComponentType<{ className?: string }>;
}> = [
  {
    id: 'general',
    label: 'General',
    description: 'Name and permanent context instructions.',
    icon: FileText,
  },
  {
    id: 'avatar',
    label: 'Avatar',
    description: 'Choose how this bot appears across the workspace.',
    icon: Palette,
  },
  {
    id: 'compaction',
    label: 'Compaction',
    description: 'Model, turn retention, and auto-compact triggers.',
    icon: SlidersHorizontal,
  },
];

function initialThreshold(value: number | null | undefined): number {
  return value != null && value > 0 ? value : snapAutoCompactTokens(null);
}

/**
 * Pure form body for the tabbed Bot Settings modal (exported so SSR unit tests
 * can render and verify each tab without a DOM portal).
 */
export function BotSettingsForm({
  bot,
  models,
  initialTab = 'general',
  saving = false,
  error = null,
  defaultConfirmDelete = false,
  onSave,
  onDelete,
  onClose,
}: BotSettingsFormProps) {
  const [activeTab, setActiveTab] = useState<BotSettingsTab>(initialTab);
  const [name, setName] = useState(bot.name);
  const [instructions, setInstructions] = useState(bot.instructions);
  const [icon, setIcon] = useState(bot.icon);
  const [compactorModel, setCompactorModel] = useState(bot.compactor_model ?? '');
  const [autoCompactTokens, setAutoCompactTokens] = useState<number>(
    initialThreshold(bot.auto_compact_tokens),
  );
  const [autoCompactOnIdle, setAutoCompactOnIdle] = useState(Boolean(bot.auto_compact_on_idle));
  const [keepRecentTurns, setKeepRecentTurns] = useState(String(bot.keep_recent_turns));
  const [confirmDelete, setConfirmDelete] = useState(defaultConfirmDelete);
  const [deleting, setDeleting] = useState(false);
  const [deleteError, setDeleteError] = useState<string | null>(null);
  const busy = saving || deleting;

  useEffect(() => {
    setActiveTab(initialTab);
  }, [initialTab]);

  useEffect(() => {
    setName(bot.name);
    setInstructions(bot.instructions);
    setIcon(bot.icon);
    setCompactorModel(bot.compactor_model ?? '');
    setAutoCompactTokens(initialThreshold(bot.auto_compact_tokens));
    setAutoCompactOnIdle(Boolean(bot.auto_compact_on_idle));
    setKeepRecentTurns(String(bot.keep_recent_turns));
  }, [
    bot.auto_compact_on_idle,
    bot.auto_compact_tokens,
    bot.compactor_model,
    bot.icon,
    bot.instructions,
    bot.keep_recent_turns,
    bot.name,
  ]);

  const parsedTurns = Number.parseInt(keepRecentTurns, 10);
  const normalizedTurns = Number.isFinite(parsedTurns)
    ? Math.min(20, Math.max(1, parsedTurns))
    : bot.keep_recent_turns;
  const trimmedName = name.trim();
  const normalizedCompactorModel = compactorModel.trim() || null;
  const normalizedThreshold =
    Number.isFinite(autoCompactTokens) && autoCompactTokens > 0 ? autoCompactTokens : null;

  const isDirty =
    trimmedName !== bot.name ||
    icon !== bot.icon ||
    instructions !== bot.instructions ||
    normalizedCompactorModel !== (bot.compactor_model ?? null) ||
    normalizedThreshold !== (bot.auto_compact_tokens ?? null) ||
    autoCompactOnIdle !== Boolean(bot.auto_compact_on_idle) ||
    normalizedTurns !== bot.keep_recent_turns;

  const canSave = !busy && trimmedName.length > 0 && isDirty;
  const currentTabMeta = NAV_TABS.find((t) => t.id === activeTab) ?? NAV_TABS[0]!;
  const avatarIndex = parseBotAvatarIndex(icon);

  const handleConfirmDelete = async () => {
    if (!onDelete || busy) return;
    setDeleting(true);
    setDeleteError(null);
    try {
      await onDelete();
      onClose();
    } catch (err) {
      setDeleteError((err as Error).message || 'Could not delete bot');
      setDeleting(false);
    }
  };

  const handleSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!canSave) return;
    void onSave({
      name: trimmedName,
      icon,
      instructions,
      compactor_model: normalizedCompactorModel,
      auto_compact_tokens: normalizedThreshold,
      auto_compact_on_idle: autoCompactOnIdle,
      keep_recent_turns: normalizedTurns,
    });
  };

  return (
    <form onSubmit={handleSubmit} className="flex min-h-0 flex-1 flex-col">
      {/* Header */}
      <div className="flex shrink-0 items-center justify-between gap-3 border-b border-border px-5 py-3.5">
        <div className="flex min-w-0 items-center gap-3">
          <BotAvatar
            icon={icon}
            sizeClass="h-9 w-9"
            roundedClass="rounded-lg"
            alt={trimmedName || bot.name}
          />
          <div className="min-w-0">
            <h2 className="truncate text-[15px] font-semibold leading-tight text-fg">
              {trimmedName || bot.name}
            </h2>
            <p className="truncate text-[11px] text-muted">Bot settings</p>
          </div>
        </div>
        <button
          type="button"
          onClick={onClose}
          disabled={busy}
          aria-label="Close"
          title="Close (Esc)"
          className="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-full border border-border bg-raised/60 text-muted transition-colors hover:bg-raised hover:text-fg disabled:opacity-50"
        >
          <X className="h-4 w-4" aria-hidden />
        </button>
      </div>

      {/* Left Sidebar + Content */}
      <div className="flex min-h-0 flex-1 flex-col md:flex-row">
        <aside className="flex shrink-0 flex-col border-b border-border bg-bg/50 md:w-52 md:border-r md:border-b-0">
          <nav
            aria-label="Bot settings sections"
            className="scroll-thin flex gap-1 overflow-x-auto px-2.5 py-2 md:flex-1 md:flex-col md:gap-0.5 md:overflow-x-visible md:overflow-y-auto md:py-3"
          >
            {NAV_TABS.map((tab) => {
              const Icon = tab.icon;
              const active = activeTab === tab.id;
              return (
                <button
                  key={tab.id}
                  type="button"
                  onClick={() => setActiveTab(tab.id)}
                  aria-current={active ? 'page' : undefined}
                  className={clsx(
                    'inline-flex shrink-0 items-center gap-2.5 rounded-lg px-3 py-2 text-left text-[13px] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[rgb(var(--accent))]',
                    active
                      ? 'bg-raised font-medium text-fg'
                      : 'text-muted hover:bg-raised/50 hover:text-fg',
                  )}
                >
                  <Icon
                    className={clsx('h-4 w-4 shrink-0', active ? 'text-accent' : 'text-faint')}
                    aria-hidden
                  />
                  <span>{tab.label}</span>
                </button>
              );
            })}
          </nav>
        </aside>

        <div className="scroll-thin min-h-0 min-w-0 flex-1 overflow-y-auto px-5 py-5 md:px-6">
          <div className="mb-4">
            <h3 className="text-[14px] font-semibold text-fg">{currentTabMeta.label}</h3>
            <p className="mt-0.5 text-[12px] text-muted">{currentTabMeta.description}</p>
          </div>

          {error ? (
            <p
              role="alert"
              className="mb-4 rounded-lg border border-danger/40 bg-danger/10 px-3 py-2 text-[12px] text-danger"
            >
              {error}
            </p>
          ) : null}

          {activeTab === 'general' ? (
            <div className="space-y-4">
              <div>
                <label htmlFor="bot-settings-name" className={LABEL_CLASS}>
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
                  <p className="mt-1 text-[11px] text-danger">Bot name cannot be empty.</p>
                ) : (
                  <p className="mt-1 text-[10px] text-faint">Up to 48 characters.</p>
                )}
              </div>

              <div>
                <label htmlFor="bot-settings-instructions" className={LABEL_CLASS}>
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
                <p className="mt-1 text-[10px] text-faint">
                  Permanent instructions included in this bot&apos;s context.
                </p>
              </div>

              {onDelete ? (
                <section
                  aria-label="Danger zone"
                  className="rounded-xl border border-danger/35 bg-danger/[0.04] p-3.5"
                >
                  <div className="flex flex-wrap items-start justify-between gap-3">
                    <div className="min-w-0 flex-1 space-y-0.5">
                      <h4 className="text-[12px] font-semibold text-danger">Danger zone</h4>
                      <p className="text-[11px] leading-snug text-muted">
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
                        className="inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-danger/40 bg-danger/10 px-2.5 py-1.5 text-[12px] font-medium text-danger transition-colors hover:bg-danger/20 disabled:opacity-50"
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
                      className="mt-3 space-y-2.5 rounded-lg border border-danger/40 bg-panel/80 p-3"
                    >
                      <p className="text-[12px] text-fg">
                        Permanently delete <span className="font-semibold">{bot.name}</span> and its session?
                      </p>
                      {deleteError ? (
                        <p role="alert" className="text-[11px] text-danger">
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
                          className="rounded-lg border border-border px-2.5 py-1 text-[12px] font-medium text-muted transition-colors hover:bg-fg/5 hover:text-fg disabled:opacity-50"
                        >
                          Cancel
                        </button>
                        <button
                          type="button"
                          disabled={deleting}
                          onClick={() => void handleConfirmDelete()}
                          className="inline-flex items-center gap-1.5 rounded-lg bg-danger px-2.5 py-1 text-[12px] font-medium text-white transition-opacity hover:opacity-90 disabled:opacity-50"
                        >
                          {deleting ? <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden /> : <Trash2 className="h-3.5 w-3.5" aria-hidden />}
                          {deleting ? 'Deleting…' : 'Confirm delete'}
                        </button>
                      </div>
                    </div>
                  ) : null}
                </section>
              ) : null}
            </div>
          ) : null}

          {activeTab === 'avatar' ? (
            <div className="space-y-4">
              <div className="flex items-center gap-3.5 rounded-xl border border-border/70 bg-surface/50 p-3.5">
                <BotAvatar
                  icon={icon}
                  sizeClass="h-16 w-16"
                  roundedClass="rounded-2xl"
                  alt={trimmedName || bot.name}
                  className="shadow-sm ring-1 ring-border/70"
                />
                <div className="min-w-0">
                  <div className="truncate text-[14px] font-semibold text-fg">
                    {trimmedName || bot.name}
                  </div>
                  <div className="mt-0.5 text-[11px] text-muted tabular-nums">
                    Avatar #{avatarIndex + 1} of {BOT_AVATAR_COUNT}
                  </div>
                </div>
              </div>

              <BotAvatarPicker
                value={icon}
                onChange={setIcon}
                gridClassName="max-h-72 grid-cols-[repeat(auto-fill,minmax(48px,1fr))]"
              />
            </div>
          ) : null}

          {activeTab === 'compaction' ? (
            <div className="space-y-4">
              <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                <div className="min-w-0">
                  <span className={LABEL_CLASS}>Compactor model</span>
                  <div className="flex items-center gap-1.5 rounded-lg border border-input-border bg-surface px-1 py-0.5">
                    <ModelPicker
                      models={[...models]}
                      value={compactorModel || null}
                      onChange={(next) => setCompactorModel(next)}
                      nativeOnly
                      placement="down"
                      disabled={saving}
                      className="min-w-0 flex-1"
                    />
                    {compactorModel ? (
                      <button
                        type="button"
                        disabled={saving}
                        onClick={() => setCompactorModel('')}
                        className="shrink-0 rounded-md px-2 py-1 text-[11px] font-medium text-muted transition-colors hover:bg-fg/10 hover:text-fg disabled:opacity-50"
                      >
                        Clear
                      </button>
                    ) : null}
                  </div>
                  <p className="mt-1 text-[10px] text-faint">
                    Defaults to the global utility model (external CLI engines excluded).
                  </p>
                </div>

                <div className="min-w-0">
                  <label htmlFor="bot-keep-turns" className={LABEL_CLASS}>
                    Keep recent turns
                  </label>
                  <input
                    id="bot-keep-turns"
                    type="number"
                    min={1}
                    max={20}
                    disabled={saving}
                    value={keepRecentTurns}
                    onChange={(event) => setKeepRecentTurns(event.target.value)}
                    className={`${INPUT_CLASS} min-h-[40px] tabular-nums`}
                  />
                  <p className="mt-1 text-[10px] text-faint">
                    Number of recent conversation turns kept verbatim (1–20).
                  </p>
                </div>
              </div>

              <AutoCompactSlider
                id="bot-auto-compact"
                label="Auto-compact threshold"
                value={autoCompactTokens}
                onChange={setAutoCompactTokens}
                disabled={saving}
              />

              <label
                htmlFor="bot-auto-compact-idle"
                className="flex cursor-pointer items-start gap-2.5 rounded-lg border border-border/70 bg-surface/50 px-3 py-2.5 transition-colors hover:border-border"
              >
                <input
                  id="bot-auto-compact-idle"
                  type="checkbox"
                  checked={autoCompactOnIdle}
                  disabled={saving}
                  onChange={(event) => setAutoCompactOnIdle(event.target.checked)}
                  className="mt-0.5 h-3.5 w-3.5 shrink-0 accent-[rgb(var(--accent))]"
                />
                <span className="min-w-0 space-y-0.5">
                  <span className="block text-[12px] font-medium text-fg">
                    Auto-compact after 1 hour of inactivity
                  </span>
                  <span className="block text-[11px] leading-snug text-faint">
                    Compacts once after 1h idle so an expired cache isn&apos;t reloaded in full; won&apos;t re-compact until a new message arrives.
                  </span>
                </span>
              </label>
            </div>
          ) : null}
        </div>
      </div>

      {/* Footer */}
      <div className="flex shrink-0 items-center justify-end gap-2 border-t border-border px-5 py-3">
        <button
          type="button"
          onClick={onClose}
          disabled={busy}
          className="rounded-lg border border-border px-3 py-1.5 text-[12px] font-medium text-muted transition-colors hover:bg-fg/5 hover:text-fg disabled:opacity-50"
        >
          Cancel
        </button>
        <button
          type="submit"
          disabled={!canSave}
          className="inline-flex items-center gap-1.5 rounded-lg bg-accent px-3.5 py-1.5 text-[12px] font-medium text-accent-fg transition-opacity hover:opacity-90 disabled:opacity-50"
        >
          {saving ? <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden /> : null}
          Save settings
        </button>
      </div>
    </form>
  );
}

/**
 * Centered tabbed modal dialog for editing a bot's name, instructions, avatar,
 * and compaction settings. Rendered via a portal to `document.body`.
 */
export function BotSettingsModal({
  open,
  bot,
  models,
  initialTab = 'general',
  saving = false,
  error = null,
  onSave,
  onDelete,
  onClose,
}: BotSettingsModalProps) {
  useEffect(() => {
    if (!open) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && !saving) {
        event.preventDefault();
        onClose();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [open, saving, onClose]);

  if (!open || typeof document === 'undefined') return null;

  return createPortal(
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Bot settings"
      className="fixed inset-0 z-modal flex items-center justify-center bg-black/60 p-4 backdrop-blur-[2px]"
      onClick={(event) => {
        if (event.target === event.currentTarget && !saving) onClose();
      }}
    >
      <div className="flex h-[min(86vh,620px)] w-[min(94vw,760px)] flex-col overflow-hidden rounded-xl border border-border/60 bg-panel shadow-floating">
        <BotSettingsForm
          bot={bot}
          models={models}
          initialTab={initialTab}
          saving={saving}
          error={error}
          onSave={onSave}
          onDelete={onDelete}
          onClose={onClose}
        />
      </div>
    </div>,
    document.body,
  );
}
