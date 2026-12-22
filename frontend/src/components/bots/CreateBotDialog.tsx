import { Loader2, X } from 'lucide-react';
import { useEffect, useState, type FormEvent } from 'react';
import {
  BOT_COLORS,
  BOT_ICONS,
  DEFAULT_AUTO_COMPACT_TOKENS,
  type CreateBotRequest,
} from '../../api/bots';
import type { ModelInfo } from '../../api/types';
import { botColorStyle, BotGlyph } from './botVisuals';

export interface CreateBotDialogProps {
  open: boolean;
  projectLabel?: string;
  models?: readonly ModelInfo[];
  pending?: boolean;
  error?: string | null;
  onSubmit: (request: CreateBotRequest) => void | Promise<void>;
  onCancel: () => void;
}

const INPUT_CLASS =
  'w-full rounded-lg border border-input-border bg-surface px-2.5 py-1.5 text-[13px] text-fg placeholder:text-faint focus:border-accent/70 focus:outline-none';
const LABEL_CLASS = 'mb-1 block text-[11px] font-medium text-muted';

/** Modal dialog for creating a Project Bot (up to 4 per project). */
export function CreateBotDialog({
  open,
  projectLabel,
  models = [],
  pending = false,
  error = null,
  onSubmit,
  onCancel,
}: CreateBotDialogProps) {
  const [name, setName] = useState('');
  const [icon, setIcon] = useState<string>('bot');
  const [color, setColor] = useState<string>('purple');
  const [instructions, setInstructions] = useState('');
  const [model, setModel] = useState('');
  const [autoCompactTokens, setAutoCompactTokens] = useState(String(DEFAULT_AUTO_COMPACT_TOKENS));

  useEffect(() => {
    if (open) {
      setName('');
      setIcon('bot');
      setColor('purple');
      setInstructions('');
      setModel('');
      setAutoCompactTokens(String(DEFAULT_AUTO_COMPACT_TOKENS));
    }
  }, [open]);

  if (!open) return null;

  const canSubmit = name.trim().length > 0 && !pending;

  const handleSubmit = (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault();
    if (!canSubmit) return;
    const req: CreateBotRequest = {
      name: name.trim(),
      icon,
      color,
    };
    const trimmedInstructions = instructions.trim();
    if (trimmedInstructions) req.instructions = trimmedInstructions;
    if (model.trim()) req.model = model.trim();
    const parsedThreshold = Number.parseInt(autoCompactTokens, 10);
    if (Number.isFinite(parsedThreshold) && parsedThreshold >= 0) {
      req.auto_compact_tokens = parsedThreshold;
    }
    void onSubmit(req);
  };

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="New project bot"
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4"
      onClick={(e) => {
        if (e.target === e.currentTarget && !pending) onCancel();
      }}
    >
      <div className="w-full max-w-md rounded-xl border border-border bg-[rgb(var(--panel))] shadow-2xl">
        <div className="flex items-center justify-between border-b border-border px-4 py-3">
          <div>
            <h2 className="text-[14px] font-semibold text-fg">New bot</h2>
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
          <div>
            <label htmlFor="bot-name-input" className={LABEL_CLASS}>
              Name
            </label>
            <input
              id="bot-name-input"
              type="text"
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="Release Manager"
              maxLength={48}
              autoFocus
              className={INPUT_CLASS}
            />
          </div>

          <div className="grid grid-cols-2 gap-3">
            <div>
              <span className={LABEL_CLASS}>Icon</span>
              <div className="flex flex-wrap gap-1.5" role="radiogroup" aria-label="Bot icon">
                {BOT_ICONS.map((item) => {
                  const selected = icon === item;
                  return (
                    <button
                      key={item}
                      type="button"
                      role="radio"
                      aria-checked={selected}
                      aria-label={item}
                      onClick={() => setIcon(item)}
                      className={`flex h-7 w-7 items-center justify-center rounded-lg border transition-colors ${
                        selected
                          ? 'border-accent bg-accent/15 text-accent'
                          : 'border-border bg-surface text-muted hover:text-fg'
                      }`}
                    >
                      <BotGlyph icon={item} name={name || item} className="h-3.5 w-3.5" />
                    </button>
                  );
                })}
              </div>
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
          </div>

          <div>
            <label htmlFor="bot-instructions-input" className={LABEL_CLASS}>
              Purpose / Instructions
            </label>
            <textarea
              id="bot-instructions-input"
              rows={3}
              value={instructions}
              onChange={(e) => setInstructions(e.target.value)}
              placeholder="Track release readiness across workspaces, summarize PRs, and escalate blockers."
              className={`${INPUT_CLASS} resize-y`}
            />
          </div>

          <div className="grid grid-cols-2 gap-3">
            <div>
              <label htmlFor="bot-model-select" className={LABEL_CLASS}>
                Model
              </label>
              {models.length > 0 ? (
                <select
                  id="bot-model-select"
                  value={model}
                  onChange={(e) => setModel(e.target.value)}
                  className={INPUT_CLASS}
                >
                  <option value="">Default model</option>
                  {models.map((m) => (
                    <option key={m.id} value={m.id}>
                      {m.name || m.id}
                    </option>
                  ))}
                </select>
              ) : (
                <input
                  id="bot-model-select"
                  type="text"
                  value={model}
                  onChange={(e) => setModel(e.target.value)}
                  placeholder="Default model"
                  className={INPUT_CLASS}
                />
              )}
            </div>

            <div>
              <label htmlFor="bot-compact-threshold" className={LABEL_CLASS}>
                Auto-compact tokens
              </label>
              <input
                id="bot-compact-threshold"
                type="number"
                min={0}
                step={10000}
                value={autoCompactTokens}
                onChange={(e) => setAutoCompactTokens(e.target.value)}
                className={`${INPUT_CLASS} tabular-nums`}
              />
            </div>
          </div>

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
              Create bot
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
