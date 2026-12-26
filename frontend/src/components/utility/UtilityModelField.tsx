// A bot's "Utility model" choice: General, Private, or in its settings a
// specific model for its notes and shortening.

import { useId } from 'react';
import { SECTION_LABEL, type UtilityModels, type UtilitySection } from '../../api/utilityModels';
import type { ModelInfo } from '../../api/types';
import { ModelPicker, shortModelName } from '../session/ModelPicker';
import { openSettingsSection } from '../../lib/openSettings';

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
  saved,
  models,
  specific,
  onSpecific,
  disabled = false,
  onLeave,
}: {
  section: UtilitySection;
  onSection: (section: UtilitySection) => void;
  saved: UtilityModels | null;
  models: readonly ModelInfo[];
  /** `null`: not using a specific model. Leave out where it can't be chosen. */
  specific?: string | null;
  onSpecific?: (model: string | null) => void;
  disabled?: boolean;
  /** Closes the dialog before the settings open. */
  onLeave?: () => void;
}) {
  const name = useId();
  const own = specific !== null && specific !== undefined;
  const missing = saved && !own && !saved[section] && (section === 'private' || saved.general_off);
  const option = (label: string, detail: string, checked: boolean, pick: () => void) => (
    <label className="flex cursor-pointer items-center gap-2 py-0.5 text-[12px] text-fg">
      <input
        type="radio"
        name={name}
        checked={checked}
        disabled={disabled}
        onChange={pick}
        className="h-3.5 w-3.5 shrink-0 accent-[rgb(var(--accent))]"
      />
      <span className="font-medium">{label}</span>
      {detail && <span className="min-w-0 truncate text-muted">{detail}</span>}
    </label>
  );
  return (
    <fieldset className="min-w-0 space-y-1">
      <legend className="sr-only">Utility model</legend>
      {(['general', 'private'] as const).map((s) => (
        <div key={s}>
          {option(SECTION_LABEL[s], sectionModelName(s, saved, models), !own && section === s, () => {
            onSection(s);
            onSpecific?.(null);
          })}
        </div>
      ))}
      {onSpecific && option('A specific model', '', own, () => onSpecific(specific ?? ''))}
      {own && onSpecific && (
        <div className="space-y-1 pl-[22px]">
          <div className="w-fit max-w-full rounded-lg border border-border px-1">
            <ModelPicker
              models={[...models]}
              value={specific || null}
              onChange={(next) => onSpecific(next)}
              nativeOnly
              emptyLabel="Choose a model"
              placement="down"
              disabled={disabled}
            />
          </div>
          <label className="flex flex-wrap items-center gap-1.5 text-[11px] text-muted">
            It writes notes and shortens the chat. Handoffs and combining use
            <select
              value={section}
              disabled={disabled}
              onChange={(e) => onSection(e.target.value as UtilitySection)}
              className="rounded-md border border-border bg-surface px-1 py-0.5 text-[11px] text-fg"
            >
              <option value="general">General</option>
              <option value="private">Private</option>
            </select>
          </label>
        </div>
      )}
      {missing && (
        <p className="text-[11px] text-warn">
          No {SECTION_LABEL[section]} utility model is chosen, so this bot’s notes and shortening wait.{' '}
          <button
            type="button"
            className="text-accent underline underline-offset-2"
            onClick={() => {
              onLeave?.();
              openSettingsSection('models');
            }}
          >
            Choose one
          </button>
        </p>
      )}
    </fieldset>
  );
}
