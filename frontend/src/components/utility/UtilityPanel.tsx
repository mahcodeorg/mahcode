// One of the two utility models: what it is for, a picker, suggestions and
// where the text goes. The two sit side by side and line up row by row.

import { useId } from 'react';
import { SECTION_LABEL, type UtilitySection } from '../../api/utilityModels';
import type { ModelInfo } from '../../api/types';
import { ExternalLink } from '../onboarding/ChoiceCard';
import { isNativeModel, ModelPicker, shortModelName } from '../session/ModelPicker';
import { Spinner } from '../ui/primitives';
import { FREE_PRIVATE_WARNING, isFreeModel, privacyNote, recordsText } from './utilityNotes';
import { emptyText, FACT_LABELS, SECTION_FACTS } from './utilityText';

export type Check = 'checking' | 'ok' | 'failed' | undefined;

/** The two panels: stacked on phones, from `side` up in columns with equal rows. */
export const PANELS_CLASS = {
  md: 'grid gap-3 md:grid-cols-2 md:grid-rows-[repeat(6,auto)]',
  lg: 'grid gap-3 lg:grid-cols-2 lg:grid-rows-[repeat(6,auto)]',
};
const PANEL_ROWS = {
  md: { panel: 'md:row-span-6 md:grid-rows-subgrid', facts: 'md:row-span-4 md:grid-rows-subgrid' },
  lg: { panel: 'lg:row-span-6 lg:grid-rows-subgrid', facts: 'lg:row-span-4 lg:grid-rows-subgrid' },
};

/** What a section may use: API models, and no recording ones for private work. */
export function sectionModels(section: UtilitySection, models: readonly ModelInfo[]): ModelInfo[] {
  const api = models.filter(isNativeModel);
  return section === 'private' ? api.filter((m) => !recordsText(m.id)) : api;
}

/** A few models worth offering: free ones for General, the user's own for Private.
 * Nothing free, or whose note says it keeps the text, is offered for Private. */
export function suggestions(
  section: UtilitySection,
  models: readonly ModelInfo[],
  free: readonly string[],
): string[] {
  const usable = sectionModels(section, models);
  if (section === 'general') {
    const own = usable.filter((m) => !m.id.startsWith('kilo/')).slice(0, 2);
    const freeOnes = free.filter((id) => usable.some((m) => m.id === id)).slice(0, 2);
    return [...own.map((m) => m.id), ...freeOnes];
  }
  return usable
    .filter((m) => !isFreeModel(m.id) && !privacyNote(m.id).keepsText)
    .slice(0, 3)
    .map((m) => m.id);
}

export function UtilityPanel({
  section,
  value,
  models,
  free = [],
  check,
  disabled = false,
  side = 'md',
  standIn,
  waiting = false,
  onChange,
}: {
  section: UtilitySection;
  value: string | null;
  models: readonly ModelInfo[];
  /** Free models that answer without a key, best first. */
  free?: readonly string[];
  check?: Check;
  disabled?: boolean;
  /** Where the two panels go side by side. */
  side?: keyof typeof PANEL_ROWS;
  /** The default model's name for `emptyText`. */
  standIn?: string | null;
  /** Nothing is chosen and nothing stands in, so work is waiting now. */
  waiting?: boolean;
  onChange: (model: string | null) => void;
}) {
  const heading = useId();
  const usable = sectionModels(section, models);
  const offered = suggestions(section, models, free);
  const note = value ? privacyNote(value) : null;
  const title = SECTION_LABEL[section];
  return (
    <section
      aria-labelledby={heading}
      className={`grid min-w-0 content-start gap-y-1.5 rounded-xl border border-border bg-surface p-3 ${PANEL_ROWS[side].panel}`}
    >
      <h3 id={heading} className="text-sm font-semibold text-fg">
        {title}
      </h3>
      <dl className={`grid content-start gap-y-1.5 text-xs leading-snug ${PANEL_ROWS[side].facts}`}>
        {(['what', 'pickFor', 'choose', 'empty'] as const).map((key) => (
          <div key={key} className="flex gap-2">
            <dt className="w-[4.75rem] shrink-0 font-medium text-fg">{FACT_LABELS[key]}</dt>
            <dd className={`min-w-0 ${key === 'empty' && waiting ? 'text-warn' : 'text-muted'}`}>
              {key === 'empty' ? emptyText(section, standIn) : SECTION_FACTS[section][key]}
            </dd>
          </div>
        ))}
      </dl>
      <div className="min-w-0 space-y-2 pt-1">
        {offered.length > 0 && (
          <div role="group" aria-label={`Suggested ${title} models`} className="flex flex-wrap gap-1.5">
            {offered.map((id) => (
              <button
                key={id}
                type="button"
                aria-pressed={value === id}
                disabled={disabled}
                onClick={() => onChange(value === id ? null : id)}
                className={`max-w-full truncate rounded-lg border px-2 py-1 text-xs transition-colors motion-reduce:transition-none ${
                  value === id ? 'border-accent bg-accent/10 text-fg' : 'border-border text-muted hover:bg-raised'
                }`}
              >
                {shortModelName(id, [...models])}
                {recordsText(id) ? ' · records text' : ''}
              </button>
            ))}
          </div>
        )}
        {usable.length > 0 ? (
          <div className="flex items-center gap-1.5">
            <div className="min-w-0 rounded-lg border border-border px-1">
              <ModelPicker
                models={usable}
                value={value}
                onChange={onChange}
                placement="down"
                nativeOnly
                emptyLabel="Choose a model"
                disabled={disabled}
              />
            </div>
            {value && (
              <button
                type="button"
                disabled={disabled}
                onClick={() => onChange(null)}
                className="rounded-md px-2 py-1 text-xs text-muted hover:bg-fg/10 hover:text-fg"
              >
                Clear
              </button>
            )}
          </div>
        ) : (
          <p className="text-xs text-muted">
            {section === 'private'
              ? 'Add a model from a provider you have a key for, or one on your own computer, to use it here.'
              : 'No model is available yet. Add one under Models & providers.'}
          </p>
        )}
        {note && (
          <p
            className={`text-xs leading-relaxed ${section === 'private' && note.keepsText ? 'text-warn' : 'text-muted'}`}
          >
            {note.text}
            {note.links.map((link) => (
              <span key={link.href}>
                {' '}
                <ExternalLink href={link.href}>{link.label}</ExternalLink>.
              </span>
            ))}
          </p>
        )}
        {section === 'private' && value && isFreeModel(value) && (
          <p className="text-xs leading-relaxed text-warn">{FREE_PRIVATE_WARNING}</p>
        )}
        <p role="status" className="flex items-center gap-1.5 text-xs text-muted empty:hidden">
          {value && check === 'checking' && (
            <>
              <Spinner className="h-3 w-3 motion-reduce:animate-none" /> Checking that it answers…
            </>
          )}
          {value && check === 'ok' && <span className="text-success">It answered just now.</span>}
          {value && check === 'failed' && (
            <span className="text-warn">
              It didn’t answer just now. Check your computer’s internet connection or choose another.
            </span>
          )}
        </p>
      </div>
    </section>
  );
}
