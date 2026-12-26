// A bot's utility model: a General and a Private card, and in the selected one
// the model that does the bot's notes and shortening.

import { useId } from 'react';
import { SECTION_LABEL, type UtilityModels, type UtilitySection } from '../../api/utilityModels';
import type { ModelInfo } from '../../api/types';
import { openSettingsSection } from '../../lib/openSettings';
import { ModelPicker, shortModelName } from '../session/ModelPicker';
import { FREE_PRIVATE_WARNING, isFreeModel, recordsText } from './utilityNotes';
import { sectionModels } from './UtilityPanel';
import { CARD_TEXT } from './utilityText';

export function sectionModelName(
  section: UtilitySection,
  saved: UtilityModels | null,
  models: readonly ModelInfo[],
): string {
  const id = saved?.[section];
  if (id) return shortModelName(id, [...models]);
  if (saved && section === 'general' && !saved.general_off) return 'your default model';
  return saved ? 'not set' : '…';
}

export function UtilityModelField({
  section,
  onSection,
  own,
  onOwn,
  saved,
  models,
  disabled = false,
  onLeave,
}: {
  section: UtilitySection;
  /** Called when the other card is picked; the caller resets `own`. */
  onSection: (section: UtilitySection) => void;
  /** The bot's own model; `null` uses the section's. */
  own: string | null;
  onOwn: (model: string | null) => void;
  saved: UtilityModels | null;
  models: readonly ModelInfo[];
  disabled?: boolean;
  /** Closes the dialog before the settings open. */
  onLeave?: () => void;
}) {
  const name = useId();
  const label = SECTION_LABEL[section];
  /** The model this bot would use: its own, or the section's. */
  const used = own ?? saved?.[section] ?? null;
  const unset = Boolean(saved && !saved[section] && (section === 'private' || saved.general_off));
  // A recording model a Private bot already has stays listed so it is shown by
  // name; no other recording model is offered.
  const usable = sectionModels(section, models);
  const offered = own && !usable.some((m) => m.id === own) ? [...usable, ...models.filter((m) => m.id === own)] : usable;
  const details = (
    <div className="space-y-1.5 px-3 pb-3">
      <div className="flex flex-wrap items-center gap-1.5">
        <div
          role="group"
          aria-label={`${label} model for this bot`}
          className="min-w-0 max-w-full rounded-lg border border-border bg-surface [&>div>button]:min-h-[44px]"
        >
          <ModelPicker
            models={offered}
            value={own}
            onChange={onOwn}
            nativeOnly
            emptyLabel={`Default: ${sectionModelName(section, saved, models)}`}
            placement="down"
            disabled={disabled}
          />
        </div>
        {own && (
          <button
            type="button"
            disabled={disabled}
            onClick={() => onOwn(null)}
            className="min-h-[44px] rounded-lg px-2 text-xs text-muted hover:bg-fg/10 hover:text-fg disabled:opacity-50"
          >
            Use default
          </button>
        )}
      </div>
      {own && (
        <p className="text-xs leading-snug text-muted">
          For notes and shortening only. Handoffs and combining use the {label} model from Settings
          {unset ? '; none is set, so they wait' : ''}.
        </p>
      )}
      {own && section === 'private' && recordsText(own) && (
        <p className="text-xs leading-snug text-warn">
          This model records what it is sent. Choose another for a Private bot.
        </p>
      )}
      {section === 'private' && used && isFreeModel(used) && !recordsText(used) && (
        <p className="text-xs leading-snug text-warn">{FREE_PRIVATE_WARNING}</p>
      )}
      {unset && !own && (
        <p className="text-xs leading-snug text-warn">
          No {label} utility model is set, so this bot’s notes and shortening wait.{' '}
          <button
            type="button"
            className="min-h-[44px] text-accent underline underline-offset-2"
            onClick={() => {
              onLeave?.();
              openSettingsSection('utility');
            }}
          >
            Choose one in Settings
          </button>
        </p>
      )}
    </div>
  );
  return (
    <fieldset className="min-w-0">
      <legend className="sr-only">Utility model</legend>
      <div className="grid grid-cols-[repeat(auto-fit,minmax(min(100%,14rem),1fr))] gap-2">
        {(['general', 'private'] as const).map((s) => {
          const selected = section === s;
          return (
            <div
              key={s}
              data-card={s}
              className={`min-w-0 rounded-xl border has-[input:focus-visible]:ring-2 has-[input:focus-visible]:ring-[rgb(var(--accent))] ${
                selected ? 'border-accent bg-accent/[0.06]' : 'border-border'
              }`}
            >
              <label className="flex min-h-[44px] cursor-pointer items-start gap-2.5 px-3 py-2.5">
                <input
                  type="radio"
                  name={name}
                  value={s}
                  checked={selected}
                  disabled={disabled}
                  onChange={() => onSection(s)}
                  aria-labelledby={`${name}-${s}-name`}
                  aria-describedby={`${name}-${s}-about`}
                  className="mt-0.5 h-4 w-4 shrink-0 accent-[rgb(var(--accent))] outline-none"
                />
                <span className="min-w-0">
                  <span id={`${name}-${s}-name`} className="block text-[13px] font-medium text-fg">
                    {SECTION_LABEL[s]}
                  </span>
                  <span id={`${name}-${s}-about`} className="block text-xs leading-snug text-muted">
                    {CARD_TEXT[s]}
                  </span>
                </span>
              </label>
              {selected && details}
            </div>
          );
        })}
      </div>
    </fieldset>
  );
}
