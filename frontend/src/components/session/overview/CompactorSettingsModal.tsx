import { Loader2, SlidersHorizontal, X } from 'lucide-react';
import { useEffect, useState, type FormEvent } from 'react';
import { createPortal } from 'react-dom';
import type { BotView, PatchBotRequest } from '../../../api/bots';
import type { ModelInfo } from '../../../api/types';
import { AutoCompactSlider, snapAutoCompactTokens } from '../../bots/AutoCompactSlider';
import { ModelPicker } from '../ModelPicker';

const INPUT_CLASS =
  'w-full rounded-lg border border-input-border bg-surface px-2.5 py-1.5 text-[13px] text-fg placeholder:text-faint focus:border-accent/70 focus:outline-none';
const LABEL_CLASS = 'mb-1 block text-[11px] font-medium text-muted';

export interface CompactorSettingsModalProps {
  open: boolean;
  bot: Pick<BotView, 'name' | 'compactor_model' | 'compactor_prompt' | 'auto_compact_tokens' | 'auto_compact_on_idle' | 'keep_recent_turns'>;
  models: readonly ModelInfo[];
  saving?: boolean;
  error?: string | null;
  onSave: (patch: Pick<PatchBotRequest, 'compactor_model' | 'compactor_prompt' | 'auto_compact_tokens' | 'auto_compact_on_idle' | 'keep_recent_turns'>) => void | Promise<void>;
  onClose: () => void;
}

export interface CompactorSettingsFormProps {
  bot: CompactorSettingsModalProps['bot'];
  models: readonly ModelInfo[];
  saving?: boolean;
  error?: string | null;
  onSave: CompactorSettingsModalProps['onSave'];
  onClose: () => void;
}

/**
 * Pure form body for the Compactor Settings modal (exported so SSR unit tests
 * can render and verify all controls without a DOM portal).
 */
export function CompactorSettingsForm({
  bot,
  models,
  saving = false,
  error = null,
  onSave,
  onClose,
}: CompactorSettingsFormProps) {
  const [compactorModel, setCompactorModel] = useState(bot.compactor_model ?? '');
  const [autoCompactTokens, setAutoCompactTokens] = useState<number>(
    bot.auto_compact_tokens != null && bot.auto_compact_tokens > 0
      ? bot.auto_compact_tokens
      : snapAutoCompactTokens(null),
  );
  const [autoCompactOnIdle, setAutoCompactOnIdle] = useState(Boolean(bot.auto_compact_on_idle));
  const [keepRecentTurns, setKeepRecentTurns] = useState(String(bot.keep_recent_turns));
  const [compactorPrompt, setCompactorPrompt] = useState(bot.compactor_prompt ?? '');

  useEffect(() => {
    setCompactorModel(bot.compactor_model ?? '');
    setAutoCompactTokens(
      bot.auto_compact_tokens != null && bot.auto_compact_tokens > 0
        ? bot.auto_compact_tokens
        : snapAutoCompactTokens(null),
    );
    setAutoCompactOnIdle(Boolean(bot.auto_compact_on_idle));
    setKeepRecentTurns(String(bot.keep_recent_turns));
    setCompactorPrompt(bot.compactor_prompt ?? '');
  }, [bot.auto_compact_on_idle, bot.auto_compact_tokens, bot.compactor_model, bot.compactor_prompt, bot.keep_recent_turns]);

  const handleSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (saving) return;
    const turnsNum = Number.parseInt(keepRecentTurns, 10);
    void onSave({
      compactor_model: compactorModel.trim() || null,
      compactor_prompt: compactorPrompt.trim() || null,
      auto_compact_tokens: Number.isFinite(autoCompactTokens) && autoCompactTokens > 0
        ? autoCompactTokens
        : null,
      auto_compact_on_idle: autoCompactOnIdle,
      keep_recent_turns: Number.isFinite(turnsNum)
        ? Math.min(20, Math.max(1, turnsNum))
        : bot.keep_recent_turns,
    });
  };

  return (
    <form onSubmit={handleSubmit} className="flex min-h-0 flex-1 flex-col">
      <div className="flex items-center justify-between gap-3 border-b border-border px-5 py-3.5">
        <div className="flex min-w-0 items-center gap-2.5">
          <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-accent/15 text-accent">
            <SlidersHorizontal className="h-4 w-4" aria-hidden />
          </span>
          <div className="min-w-0">
            <h2 className="truncate text-[15px] font-semibold text-fg">Compactor settings</h2>
            <p className="truncate text-[11px] text-muted">{bot.name}</p>
          </div>
        </div>
        <button
          type="button"
          onClick={onClose}
          disabled={saving}
          aria-label="Close"
          className="flex h-8 w-8 shrink-0 items-center justify-center rounded-md text-muted transition-colors hover:bg-fg/10 hover:text-fg disabled:opacity-50"
        >
          <X className="h-4 w-4" aria-hidden />
        </button>
      </div>

      <div className="scroll-thin min-h-0 flex-1 space-y-4 overflow-y-auto px-5 py-4">
        {error ? (
          <p role="alert" className="rounded-lg border border-danger/40 bg-danger/10 px-3 py-2 text-[12px] text-danger">
            {error}
          </p>
        ) : null}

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

        <div>
          <label htmlFor="bot-compactor-prompt" className={LABEL_CLASS}>
            Compactor prompt
          </label>
          <textarea
            id="bot-compactor-prompt"
            rows={8}
            disabled={saving}
            value={compactorPrompt}
            onChange={(event) => setCompactorPrompt(event.target.value)}
            placeholder="Optional custom instructions for summarizing older conversation turns..."
            className={`${INPUT_CLASS} min-h-[180px] resize-y font-mono text-[12px] leading-relaxed`}
          />
          <p className="mt-1 text-[10px] text-faint">
            Leave empty to use the built-in compaction prompt.
          </p>
        </div>
      </div>

      <div className="flex items-center justify-end gap-2 border-t border-border px-5 py-3">
        <button
          type="button"
          onClick={onClose}
          disabled={saving}
          className="rounded-lg border border-border px-3 py-1.5 text-[12px] font-medium text-muted transition-colors hover:bg-fg/5 hover:text-fg disabled:opacity-50"
        >
          Cancel
        </button>
        <button
          type="submit"
          disabled={saving}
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
 * Centered modal dialog for editing a bot's rolling compactor settings,
 * rendered via a portal to `document.body` so it escapes floating cards.
 */
export function CompactorSettingsModal({
  open,
  bot,
  models,
  saving = false,
  error = null,
  onSave,
  onClose,
}: CompactorSettingsModalProps) {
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
      aria-label="Compactor settings"
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4"
      onClick={(event) => {
        if (event.target === event.currentTarget && !saving) onClose();
      }}
    >
      <div className="flex max-h-[88vh] w-[min(94vw,680px)] flex-col overflow-hidden rounded-xl border border-border bg-[rgb(var(--panel))] shadow-floating">
        <CompactorSettingsForm
          bot={bot}
          models={models}
          saving={saving}
          error={error}
          onSave={onSave}
          onClose={onClose}
        />
      </div>
    </div>,
    document.body,
  );
}
