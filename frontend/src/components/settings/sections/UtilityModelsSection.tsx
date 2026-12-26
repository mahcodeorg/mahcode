import { AlertCircle } from 'lucide-react';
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
import { UtilityPanel } from '../../utility/UtilityPanel';
import { SettingRow, SettingsGroup } from '../SettingsParts';

/** 1 to 10, plus a larger value set through the API. */
function limitChoices(current: number): number[] {
  const choices = Array.from({ length: 10 }, (_, i) => i + 1);
  return choices.includes(current) ? choices : [...choices, current];
}

export interface UtilityModelsCardProps {
  api?: ApiClient;
  models?: ModelInfo[];
}

/** Settings for the General and Private utility models. */
export function UtilityModelsCard({ api, models = [] }: UtilityModelsCardProps) {
  const [saved, setSaved] = useState<UtilityModels | null>(null);
  const [saving, setSaving] = useState(false);
  const [status, setStatus] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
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
      setStatus('Saved parallel call limit.');
    } catch (err) {
      setError((err as Error).message || 'Could not save the parallel call limit.');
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
        if (active) setError(err.message || 'Could not load the utility models.');
      });
    return () => {
      active = false;
    };
  }, [api]);

  const persist = async (patch: UtilityModelsPatch) => {
    if (!api) return;
    setSaving(true);
    setError(null);
    setStatus(null);
    try {
      setSaved(await putUtilityModels(api.workspaceClient(), patch));
      setStatus('Saved.');
    } catch (err) {
      setError((err as Error).message.replace(/^\d+ (bad request: )?/, '') || 'Could not save.');
    } finally {
      setSaving(false);
    }
  };

  const disabled = !saved || saving;
  const defaultRow = (kind: 'new_project_bots' | 'new_personal_bots', title: string) => (
    <SettingRow title={title}>
      <select
        aria-label={title}
        className="min-h-[34px] rounded-lg border border-border bg-surface px-2.5 text-xs text-fg focus:border-accent focus:outline-none"
        value={saved?.[kind] ?? 'general'}
        disabled={disabled}
        onChange={(e) => void persist({ [kind]: e.target.value as UtilitySection })}
      >
        {(['general', 'private'] as const).map((section) => (
          <option key={section} value={section}>
            {SECTION_LABEL[section]}
          </option>
        ))}
      </select>
    </SettingRow>
  );

  return (
    <SettingsGroup
      title="Utility models"
      aside={
        status ? (
          <span className="text-[11px] text-success" role="status">
            {status}
          </span>
        ) : null
      }
    >
      <div className="space-y-2 px-3.5 py-3">
        <p className="text-xs leading-relaxed text-muted">
          A utility model shortens long chats, writes a bot’s notes and prepares handoffs in the background, so it
          matters for how well long chats work. Each bot uses the General or the Private one. This only chooses who
          gets that background work: the chat itself still goes to the model the chat runs on.
        </p>
        {(['general', 'private'] as const).map((section) => (
          <UtilityPanel
            key={section}
            section={section}
            value={saved?.[section] ?? null}
            models={models}
            free={saved?.free_models ?? []}
            disabled={disabled}
            onChange={(model) => void persist({ [section]: model })}
          />
        ))}
        {saved?.general_off ? (
          <p className="text-xs text-warn">
            No General utility model is chosen: long chats of General bots aren’t shortened and they keep no notes.
          </p>
        ) : null}
      </div>
      {defaultRow('new_project_bots', 'New project bots use')}
      {defaultRow('new_personal_bots', 'New personal bots use')}
      {limit !== null ? (
        <SettingRow
          title="Parallel utility calls"
          hint="How many compactions, summaries, titles and other utility model calls run at once. The rest wait their turn. Chat turns are never limited."
        >
          <select
            aria-label="Parallel utility calls"
            className="min-h-[34px] rounded-lg border border-border bg-surface px-2.5 text-xs text-fg focus:border-accent focus:outline-none"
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
      ) : null}
      {error ? (
        <div
          role="alert"
          className="flex items-start gap-2 px-3.5 py-2.5 text-xs text-danger"
        >
          <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0" aria-hidden />
          <span className="min-w-0 break-words">{error}</span>
        </div>
      ) : null}
    </SettingsGroup>
  );
}
