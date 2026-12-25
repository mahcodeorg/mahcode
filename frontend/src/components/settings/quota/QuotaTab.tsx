import { AlertCircle, Gauge } from 'lucide-react';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { ApiError } from '../../../api/errors';
import type { ApiClient } from '../../../api/http';
import type { MahcodeSocket } from '../../../api/ws';
import {
  DEFAULT_QUOTA_WARMUP_SETTINGS,
  type QuotaWarmupSettings,
} from '../../../api/quotaWarmupTypes';
import type { ModelInfo } from '../../../api/types';
import { DEFAULT_USAGE_PREFS, type UsagePrefs } from '../../../api/usage';
import { isAntigravityModel } from '../../../session/quotaModel';
import { ModelPicker } from '../../session/ModelPicker';
import { Button, Spinner } from '../../ui/primitives';
import { Switch } from '../../ui/Switch';
import { toast } from '../../ui/Toast';
import { UsageSettings } from '../../usage/UsageSettings';
import type { UsageSettingsProviderItem } from '../../usage/usageSettingsModel';
import { useUsageOverview } from '../../usage/useUsageOverview';
import type { UiPrefsAccess } from '../settingsTypes';

function warmupErrorMessage(error: unknown): string {
  if (error instanceof ApiError) return error.detail || error.message;
  if (error instanceof Error) return error.message;
  return String(error);
}

function normalizeModelValue(model: string | null | undefined): string | null {
  const trimmed = model?.trim();
  return trimmed ? trimmed : null;
}

function isSelectableWarmupModel(modelId: string): boolean {
  if (!isAntigravityModel(modelId)) return false;
  const slash = modelId.indexOf('/');
  if (slash < 0) return false;
  const slug = modelId.slice(slash + 1).trim().toLowerCase();
  return slug.length > 0 && slug !== 'default';
}

function isWarmupSettingsDirty(saved: QuotaWarmupSettings, draft: QuotaWarmupSettings): boolean {
  return (
    saved.enabled !== draft.enabled ||
    normalizeModelValue(saved.model) !== normalizeModelValue(draft.model)
  );
}

export interface QuotaSectionProps {
  draft: QuotaWarmupSettings;
  models: ModelInfo[];
  loading: boolean;
  saving: boolean;
  dirty: boolean;
  error: string | null;
  onChange: (patch: Partial<QuotaWarmupSettings>) => void;
  onSave: () => void;
}

export function QuotaSection({
  draft,
  models,
  loading,
  saving,
  dirty,
  error,
  onChange,
  onSave,
}: QuotaSectionProps) {
  const antigravityModels = useMemo(
    () => models.filter((model) => isSelectableWarmupModel(model.id)),
    [models],
  );
  const selectedModel = normalizeModelValue(draft.model);
  const controlsDisabled = loading || saving;

  return (
    <section className="space-y-3" aria-label="Quota warm-up settings">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h3 className="flex items-center gap-2 text-xs font-medium text-fg">
          <Gauge className="h-3.5 w-3.5 text-muted" aria-hidden />
          <span>Weekly quota warm-up</span>
        </h3>
        <Button
          variant="primary"
          className="min-h-[34px] px-3 text-xs"
          disabled={!dirty || controlsDisabled}
          onClick={onSave}
        >
          {saving ? <Spinner className="h-3.5 w-3.5" /> : null}
          <span>{dirty ? 'Save changes' : 'Saved'}</span>
        </Button>
      </div>

      {error && (
        <div
          role="alert"
          className="flex items-start gap-2 rounded-lg border border-danger/40 bg-danger/10 px-3 py-2 text-xs text-danger"
        >
          <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0" aria-hidden />
          <span className="min-w-0 break-words">{error}</span>
        </div>
      )}

      <div className="divide-y divide-border rounded-xl border border-border bg-bg/40">
        <div className="flex items-center justify-between gap-3 p-3.5">
          <div className="min-w-0">
            <div className="text-sm font-medium text-fg">Warm up after weekly reset</div>
            <div className="text-xs text-muted">
              One minute after a weekly quota resets, send a tiny prompt through the Antigravity CLI so the new cycle
              starts counting right away. Off by default.
            </div>
          </div>
          <Switch
            label="Warm up after weekly reset"
            checked={draft.enabled}
            disabled={controlsDisabled}
            onChange={(enabled) => onChange({ enabled })}
          />
        </div>

        <div className="flex flex-col gap-2 p-3.5 sm:flex-row sm:items-center sm:justify-between">
          <div className="min-w-0">
            <div className="text-sm font-medium text-fg">Warm-up model</div>
            <div className="text-xs text-muted">
              Preferred Antigravity model for the warm-up prompt. Leave empty to use the CLI default; other resetting
              quota groups automatically use a matching Antigravity model.
            </div>
          </div>
          <div className="flex items-center gap-1.5 sm:shrink-0">
            <ModelPicker
              models={antigravityModels}
              value={selectedModel}
              onChange={(model) => onChange({ model })}
              placement="down"
              disabled={controlsDisabled}
            />
            {selectedModel && (
              <Button
                variant="ghost"
                className="min-h-[34px] px-2 text-xs"
                disabled={controlsDisabled}
                onClick={() => onChange({ model: null })}
              >
                Clear
              </Button>
            )}
          </div>
        </div>
      </div>
    </section>
  );
}

export interface QuotaTabProps {
  api?: ApiClient;
  socket?: MahcodeSocket;
  models?: ModelInfo[];
  ui?: UiPrefsAccess;
  usageProviders?: readonly UsageSettingsProviderItem[];
}

export function QuotaTab({ api, socket, models = [], ui, usageProviders }: QuotaTabProps) {
  const usageState = useUsageOverview(api, socket);
  const providers: readonly UsageSettingsProviderItem[] =
    usageProviders ?? usageState.overview?.providers ?? [];
  const usagePrefs = ui?.prefs.usage ?? DEFAULT_USAGE_PREFS;
  const handleUsageChange = useCallback(
    (next: UsagePrefs) => {
      ui?.update({ prefs: { usage: next } });
    },
    [ui],
  );

  const [saved, setSaved] = useState<QuotaWarmupSettings>(DEFAULT_QUOTA_WARMUP_SETTINGS);
  const [draft, setDraft] = useState<QuotaWarmupSettings>(DEFAULT_QUOTA_WARMUP_SETTINGS);
  const [loading, setLoading] = useState(Boolean(api));
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!api) {
      setLoading(false);
      return;
    }
    let active = true;
    setLoading(true);
    void (async () => {
      try {
        const settings = await api.getQuotaWarmupSettings();
        if (!active) return;
        setSaved(settings);
        setDraft(settings);
        setError(null);
      } catch (err) {
        if (active) setError(warmupErrorMessage(err));
      } finally {
        if (active) setLoading(false);
      }
    })();
    return () => {
      active = false;
    };
  }, [api]);

  const dirty = isWarmupSettingsDirty(saved, draft);

  const handleSave = useCallback(async () => {
    if (!api) return;
    setSaving(true);
    setError(null);
    try {
      const updated = await api.updateQuotaWarmupSettings({
        ...draft,
        model: normalizeModelValue(draft.model),
      });
      setSaved(updated);
      setDraft(updated);
      toast('Quota warm-up settings saved');
    } catch (err) {
      setError(warmupErrorMessage(err));
    } finally {
      setSaving(false);
    }
  }, [api, draft]);

  return (
    <div className="space-y-6">
      <header className="pr-10">
        <h2 data-section-title className="text-lg font-semibold tracking-tight text-fg">Quota</h2>
        <p className="mt-0.5 text-xs text-muted">
          Configure the usage panel and automatic weekly quota warm-up.
        </p>
      </header>

      <UsageSettings
        prefs={usagePrefs}
        providers={providers}
        onChange={handleUsageChange}
      />

      <QuotaSection
        draft={draft}
        models={models}
        loading={loading}
        saving={saving}
        dirty={dirty}
        error={error}
        onChange={(patch) => setDraft((prev) => ({ ...prev, ...patch }))}
        onSave={handleSave}
      />
    </div>
  );
}
