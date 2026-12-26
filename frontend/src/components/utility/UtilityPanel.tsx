// One of the two utility models: the model first, then where its text goes (or
// what happens without one), suggestions and what it is for. The two sit side by side and line up row by row.

import { Briefcase, Check, Code2, Coffee, Globe, HeartPulse, Users, Wallet, type LucideIcon } from 'lucide-react';
import { useId } from 'react';
import { SECTION_LABEL, type UtilitySection } from '../../api/utilityModels';
import type { ModelInfo } from '../../api/types';
import { ExternalLink } from '../onboarding/ChoiceCard';
import { isNativeModel, shortModelName } from '../session/ModelPicker';
import { Spinner } from '../ui/primitives';
import { ModelControl } from './ModelControl';
import { SectionTile } from './sectionIdentity';
import { StatusLine } from './StatusLine';
import { FREE_PRIVATE_WARNING, isFreeModel, privacyNote, recordsText } from './utilityNotes';
import { CHOOSE, emptyText, GOOD_FOR, TAGLINE } from './utilityText';

export type CheckState = 'checking' | 'ok' | 'failed' | undefined;

/** The two panels: stacked on phones, from `side` up in columns with equal rows. */
export const PANELS_CLASS = {
  md: 'grid gap-3 md:grid-cols-2 md:grid-rows-[repeat(5,auto)] md:gap-y-0',
  lg: 'grid gap-3 lg:grid-cols-2 lg:grid-rows-[repeat(5,auto)] lg:gap-y-0',
};
const PANEL_ROWS = {
  md: 'md:row-span-5 md:grid-rows-subgrid',
  lg: 'lg:row-span-5 lg:grid-rows-subgrid',
};
const GOOD_FOR_ICONS: Record<(typeof GOOD_FOR)[UtilitySection][number], LucideIcon> = {
  Coding: Code2,
  Public: Globe,
  Everyday: Coffee,
  Family: Users,
  Health: HeartPulse,
  Money: Wallet,
  'Client work': Briefcase,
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
  loading = false,
  onChange,
}: {
  section: UtilitySection;
  value: string | null;
  models: readonly ModelInfo[];
  /** Free models that answer without a key, best first. */
  free?: readonly string[];
  check?: CheckState;
  disabled?: boolean;
  /** Where the two panels go side by side. */
  side?: keyof typeof PANEL_ROWS;
  /** The default model's name for `emptyText`. */
  standIn?: string | null;
  /** Nothing is chosen and nothing stands in, so work is waiting now. */
  waiting?: boolean;
  /** What is chosen isn't known yet. */
  loading?: boolean;
  onChange: (model: string | null) => void;
}) {
  const heading = useId();
  const usable = sectionModels(section, models);
  const offered = suggestions(section, models, free);
  const note = value ? privacyNote(value) : null;
  const title = SECTION_LABEL[section];
  // Each block below is one row, kept even when empty so both panels line up.
  return (
    <section
      aria-labelledby={heading}
      className={`grid min-w-0 content-start rounded-xl border border-border bg-surface p-3 sm:p-4 ${PANEL_ROWS[side]}`}
    >
      <div className="flex items-center gap-3">
        <SectionTile section={section} />
        <div className="min-w-0">
          <h3 id={heading} className="text-[15px] font-semibold leading-tight text-fg">
            {title}
          </h3>
          <p className="text-xs leading-snug text-muted">{TAGLINE[section]}</p>
        </div>
      </div>
      <div className="min-w-0 pt-3">
        {usable.length > 0 ? (
          <ModelControl
            groupLabel={`${title} model`}
            models={usable}
            value={value}
            emptyLabel="Choose a model"
            clearText="Clear"
            clearLabel={`Clear ${title} model`}
            disabled={disabled}
            onChange={onChange}
          />
        ) : (
          <p className="text-xs text-muted">
            {section === 'private'
              ? 'Add a model from a provider you have a key for, or one on your own computer, to use it here.'
              : 'No model is available yet. Add one under Models & providers.'}
          </p>
        )}
      </div>
      <div className="min-w-0">
        {!value && !loading && (
          <div className="pt-2">
            <StatusLine tone={waiting ? 'waiting' : 'calm'}>{emptyText(section, standIn)}</StatusLine>
          </div>
        )}
        <div className={value ? 'space-y-1.5 pt-2' : undefined}>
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
            <StatusLine tone="warn">{FREE_PRIVATE_WARNING}</StatusLine>
          )}
          <div role="status" className="empty:hidden">
            {value && check === 'checking' && (
              <p className="flex items-center gap-1.5 text-xs text-muted">
                <Spinner className="h-3.5 w-3.5 motion-reduce:animate-none" /> Checking that it answers…
              </p>
            )}
            {value && check === 'ok' && <StatusLine tone="ok">It answered just now.</StatusLine>}
            {value && check === 'failed' && (
              <StatusLine tone="warn">
                It didn’t answer just now. Check your computer’s internet connection or choose another.
              </StatusLine>
            )}
          </div>
        </div>
      </div>
      <div className="min-w-0">
        {offered.length > 0 && (
          <div role="group" aria-label={`Suggested ${title} models`} className="flex flex-wrap items-center gap-x-1.5 pt-3 can-hover:gap-y-1.5">
            <span aria-hidden="true" className="w-full text-2xs text-muted">
              Suggested
            </span>
            {offered.map((id) => (
              <button
                key={id}
                type="button"
                aria-pressed={value === id}
                disabled={disabled}
                onClick={() => onChange(value === id ? null : id)}
                className="group flex min-h-[44px] min-w-[44px] max-w-full items-center rounded-full outline-none disabled:opacity-50 can-hover:min-h-0"
              >
                <span
                  className={`flex min-h-[32px] min-w-0 items-center gap-1 rounded-full border px-3 text-xs transition-colors group-focus-visible:ring-2 group-focus-visible:ring-accent motion-reduce:transition-none can-hover:min-h-[30px] ${
                    value === id
                      ? 'border-accent bg-accent/10 text-fg'
                      : 'border-border text-muted group-hover:bg-raised group-hover:text-fg'
                  }`}
                >
                  {value === id && <Check aria-hidden="true" className="h-3 w-3 shrink-0" />}
                  <span className="truncate">
                    {shortModelName(id, [...models])}
                    {recordsText(id) ? ' · records text' : ''}
                  </span>
                </span>
              </button>
            ))}
          </div>
        )}
      </div>
      <div className="min-w-0 pt-3">
        <div className="space-y-2 border-t border-border/70 pt-3">
          <ul aria-label={`${title} is good for`} className="flex flex-wrap gap-1.5">
            {GOOD_FOR[section].map((use) => {
              const Icon = GOOD_FOR_ICONS[use];
              return (
                <li key={use} className="flex items-center gap-1 rounded-md bg-raised px-2 py-1 text-xs text-fg">
                  <Icon aria-hidden="true" className="h-3.5 w-3.5 shrink-0 text-muted" />
                  {use}
                </li>
              );
            })}
          </ul>
          <p className="text-xs leading-relaxed text-muted">{CHOOSE[section]}</p>
        </div>
      </div>
    </section>
  );
}
