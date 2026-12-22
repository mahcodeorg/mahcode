import { AlertCircle } from 'lucide-react';
import { useEffect, useState } from 'react';
import type { ApiClient } from '../../../api/http';
import type { ModelInfo } from '../../../api/types';
import { ModelPicker } from '../../session/ModelPicker';
import { Button } from '../../ui/primitives';
import { SettingRow, SettingsGroup } from '../SettingsParts';

export interface UtilityModelsCardProps {
  api?: ApiClient;
  models?: ModelInfo[];
}

/**
 * Settings card for the global default utility model (`handoff_model` pref),
 * used for compacting, summarizing, and handoffs when no per-bot or per-session
 * override is configured.
 */
export function UtilityModelsCard({ api, models = [] }: UtilityModelsCardProps) {
  const [model, setModel] = useState<string | null>(null);
  const [loading, setLoading] = useState(Boolean(api));
  const [saving, setSaving] = useState(false);
  const [status, setStatus] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!api) {
      setLoading(false);
      return;
    }
    let active = true;
    setLoading(true);
    setError(null);
    api
      .getHandoffModel()
      .then((res) => {
        if (!active) return;
        setModel(res?.model ?? null);
      })
      .catch((err: Error) => {
        if (!active) return;
        setError(err.message || 'Could not load default utility model.');
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [api]);

  const persist = async (next: string | null) => {
    if (!api) {
      setModel(next);
      return;
    }
    setSaving(true);
    setError(null);
    setStatus(null);
    try {
      const saved = await api.setHandoffModel(next);
      setModel(saved?.model ?? null);
      setStatus(saved?.model ? 'Saved default utility model.' : 'Reset to daemon default.');
    } catch (err) {
      setError((err as Error).message || 'Could not save default utility model.');
    } finally {
      setSaving(false);
    }
  };

  const disabled = loading || saving || !api;

  return (
    <SettingsGroup
      title="Utility Models"
      aside={
        status ? (
          <span className="text-[11px] text-success" role="status">
            {status}
          </span>
        ) : null
      }
    >
      <SettingRow
        title="Default utility model"
        hint="Used as the default for compacting, summarizing, and handoffs. Leave empty to fall back to the daemon default (external CLI engines excluded)."
      >
        <ModelPicker
          models={models}
          value={model}
          onChange={(next) => void persist(next)}
          nativeOnly
          placement="down"
          disabled={disabled}
        />
        {model ? (
          <Button
            variant="ghost"
            className="min-h-[34px] px-2 text-xs"
            disabled={disabled}
            onClick={() => void persist(null)}
          >
            Clear
          </Button>
        ) : null}
      </SettingRow>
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
