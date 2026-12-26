// One of the two utility models: what it is for, a picker, suggestions and
// where the text goes.

import { useId } from 'react';
import type { UtilitySection } from '../../api/utilityModels';
import type { ModelInfo } from '../../api/types';
import { ExternalLink } from '../onboarding/ChoiceCard';
import { isNativeModel, ModelPicker, shortModelName } from '../session/ModelPicker';
import { Spinner } from '../ui/primitives';
import { privacyNote, recordsText } from './utilityNotes';

export type Check = 'checking' | 'ok' | 'failed' | undefined;

export const PANEL_TEXT: Record<UtilitySection, { title: string; about: string }> = {
  general: {
    title: 'General work',
    about: 'For work where you don’t mind if the provider records the text or learns from it. Free and cheap models are fine.',
  },
  private: {
    title: 'Private work',
    about: 'For text you don’t want recorded or used for training. Pick a provider whose terms you trust, or a model on your own computer.',
  },
};

/** What a section may use: API models, and no recording ones for private work. */
export function sectionModels(section: UtilitySection, models: readonly ModelInfo[]): ModelInfo[] {
  const api = models.filter(isNativeModel);
  return section === 'private' ? api.filter((m) => !recordsText(m.id)) : api;
}

/** A few models worth offering: free ones for General, the user's own for Private.
 * Nothing whose note says it keeps the text is offered for Private. */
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
  return usable.filter((m) => !privacyNote(m.id).keepsText).slice(0, 3).map((m) => m.id);
}

export function UtilityPanel({
  section,
  value,
  models,
  free = [],
  check,
  disabled = false,
  onChange,
}: {
  section: UtilitySection;
  value: string | null;
  models: readonly ModelInfo[];
  /** Free models that answer without a key, best first. */
  free?: readonly string[];
  check?: Check;
  disabled?: boolean;
  onChange: (model: string | null) => void;
}) {
  const heading = useId();
  const usable = sectionModels(section, models);
  const offered = suggestions(section, models, free);
  const note = value ? privacyNote(value) : null;
  const { title, about } = PANEL_TEXT[section];
  return (
    <section aria-labelledby={heading} className="min-w-0 space-y-2 rounded-xl border border-border bg-surface p-3">
      <h3 id={heading} className="text-sm font-semibold text-fg">
        {title}
      </h3>
      <p className="text-xs leading-relaxed text-muted">{about}</p>
      {offered.length > 0 && (
        <div role="group" aria-label={`Suggested for ${title.toLowerCase()}`} className="flex flex-wrap gap-1.5">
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
            : 'No model is available yet. Add one under Models.'}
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
    </section>
  );
}
