import { useEffect, useState } from 'react';
import type { ApiClient } from '../../../api/http';
import {
  getUtilityModels,
  putUtilityModels,
  SECTION_LABEL,
  type UtilityModels,
  type UtilityModelsPatch,
  type UtilitySection,
} from '../../../api/utilityModels';
import type { ModelInfo } from '../../../api/types';
import { PANELS_CLASS, UtilityPanel } from '../../utility/UtilityPanel';
import { WhyItMatters } from '../../utility/WhyItMatters';
import { UTILITY_INTRO } from '../../utility/utilityText';
import { Notice, SectionHeader, SettingRow, SettingsGroup } from '../SettingsParts';

/** 1 to 10, plus a larger value set through the API. */
function limitChoices(current: number): number[] {
  const choices = Array.from({ length: 10 }, (_, i) => i + 1);
  return choices.includes(current) ? choices : [...choices, current];
}

export interface UtilityModelsSectionProps {
  api?: ApiClient;
  models?: ModelInfo[];
}

/** Which part of the page the last save or failure belongs to. */
type Area = UtilitySection | 'defaults' | 'limit' | 'load';

/** Settings > Utility models: the General and Private models and the defaults. */
export function UtilityModelsSection({ api, models = [] }: UtilityModelsSectionProps) {
  const [saved, setSaved] = useState<UtilityModels | null>(null);
  const [saving, setSaving] = useState(false);
  const [status, setStatus] = useState<Area | null>(null);
  const [error, setError] = useState<{ area: Area; text: string } | null>(null);
  const [limit, setLimit] = useState<number | null>(null);

  useEffect(() => {
    let active = true;
    // An older daemon has no such setting: the row stays hidden.
    api
      ?.getUtilityConcurrency?.()
      .then((res) => {
        if (active && typeof res?.limit === 'number') setLimit(res.limit);
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [api]);

  const persistLimit = async (next: number) => {
    if (!api) return;
    setSaving(true);
    setError(null);
    setStatus(null);
    try {
      setLimit((await api.setUtilityConcurrency(next)).limit);
      setStatus('limit');
    } catch (err) {
      setError({ area: 'limit', text: (err as Error).message || 'Could not save the parallel call limit.' });
    } finally {
      setSaving(false);
    }
  };

  useEffect(() => {
    if (typeof api?.workspaceClient !== 'function') return;
    let active = true;
    setError(null);
    getUtilityModels(api.workspaceClient())
      .then((next) => {
        if (active) setSaved(next);
      })
      .catch((err: Error) => {
        if (active) setError({ area: 'load', text: err.message || 'Could not load the utility models.' });
      });
    return () => {
      active = false;
    };
  }, [api]);

  const persist = async (area: Area, patch: UtilityModelsPatch) => {
    if (!api) return;
    setSaving(true);
    setError(null);
    setStatus(null);
    try {
      setSaved(await putUtilityModels(api.workspaceClient(), patch));
      setStatus(area);
    } catch (err) {
      setError({ area, text: (err as Error).message.replace(/^\d+ (bad request: )?/, '') || 'Could not save.' });
    } finally {
      setSaving(false);
    }
  };

  const disabled = !saved || saving;
  const defaultRow = (kind: 'new_project_bots' | 'new_personal_bots', title: string) => (
    <SettingRow title={title}>
      <select
        aria-label={title}
        className="min-h-[44px] rounded-lg border border-border bg-surface px-2.5 text-xs text-fg focus:border-accent focus:outline-none sm:min-h-[34px]"
        value={saved?.[kind] ?? 'general'}
        disabled={disabled}
        onChange={(e) => void persist('defaults', { [kind]: e.target.value as UtilitySection })}
      >
        {(['general', 'private'] as const).map((section) => (
          <option key={section} value={section}>
            {SECTION_LABEL[section]}
          </option>
        ))}
      </select>
    </SettingRow>
  );

  const note = (area: Area) => (
    <>
      <p role="status" className="px-1 text-xs text-success empty:hidden">
        {status === area ? 'Saved.' : ''}
      </p>
      {error?.area === area ? <Notice tone="danger">{error.text}</Notice> : null}
    </>
  );

  return (
    <div className="space-y-6">
      <SectionHeader title="Utility models" description={UTILITY_INTRO} />
      {note('load')}
      <WhyItMatters compact />
      <div className="space-y-2">
        <div className={PANELS_CLASS.lg}>
          {(['general', 'private'] as const).map((section) => (
            <UtilityPanel
              key={section}
              section={section}
              side="lg"
              value={saved?.[section] ?? null}
              models={models}
              free={saved?.free_models ?? []}
              disabled={disabled}
              standIn={saved?.general_off ? null : undefined}
              waiting={Boolean(saved && !saved[section] && (section === 'private' || saved.general_off))}
              onChange={(model) => void persist(section, { [section]: model })}
            />
          ))}
        </div>
        {note('general')}
        {note('private')}
      </div>
      <SettingsGroup title="Defaults for new bots">
        {defaultRow('new_project_bots', 'New project bots use')}
        {defaultRow('new_personal_bots', 'New personal bots use')}
      </SettingsGroup>
      {note('defaults')}
      {limit !== null ? (
        <SettingsGroup title="Parallel calls">
          <SettingRow
            title="Parallel utility calls"
            hint="How many compactions, summaries, titles and other utility model calls run at once. The rest wait their turn. Chat turns are never limited."
          >
            <select
              aria-label="Parallel utility calls"
              className="min-h-[44px] rounded-lg border border-border bg-surface px-2.5 text-xs text-fg focus:border-accent focus:outline-none sm:min-h-[34px]"
              value={limit}
              disabled={disabled}
              onChange={(e) => void persistLimit(Number(e.target.value))}
            >
              {limitChoices(limit).map((n) => (
                <option key={n} value={n}>
                  {n}
                </option>
              ))}
            </select>
          </SettingRow>
        </SettingsGroup>
      ) : null}
      {note('limit')}
    </div>
  );
}
